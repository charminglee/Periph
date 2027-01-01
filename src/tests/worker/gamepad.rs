use super::*;

fn devices() -> Devices {
    Devices {
        path:         None,
        book:         Book {
            salt:    [3; 16],
            next:    1,
            records: vec![],
        },
        config_error: None,
        endpoints:    vec![],
        state:        GamepadSnapshot::default(),
        generation:   100,
    }
}

fn pad(path: &str, identity: Option<&str>, transport: Transport, code: Option<&str>) -> Endpoint {
    Endpoint {
        pad: Gamepad {
            path: path.into(),
            transport,
            connection: Connection::Online,
            color_code: code.map(str::to_string),
            ..Default::default()
        },
        identity: identity.map(str::to_string),
        xbox_usb_identity: None,
        arrival: 1,
    }
}

#[test]
fn two_of_each_model_can_mix_transports_and_disconnect_independently() {
    let mut list = devices();
    let mut usb = pad("x-usb", Some("usb-one"), Transport::Usb, None);
    let mut bt = pad("x-bt", Some("aa1100220033"), Transport::Bluetooth, None);
    usb.pad.model = Model::XboxSeries;
    bt.pad.model = Model::XboxSeries;
    let ds = pad("d-usb", Some("aa1100220033"), Transport::Usb, Some("ZE"));
    let anonymous = pad("d-bt", None, Transport::Bluetooth, None);
    list.update(vec![ds, usb.clone(), bt.clone(), anonymous.clone()], list.book.clone());
    let initial = list.state.devices.clone();
    assert_eq!(initial.len(), 4);
    assert_eq!(initial[0].edition.as_deref(), Some("《原神》限定版"));
    assert!(initial[1..].iter().all(|d| d.edition.is_none()));
    assert!(initial[3].temporary);
    assert_ne!(initial[1].name, initial[2].name);
    list.update(vec![usb, anonymous, bt], list.book.clone());
    assert_eq!(list.state.devices[0].connection, Connection::Missing);
    assert_eq!(list.state.devices[1..], initial[1..]);
    assert!(
        list.command(
            initial[2].generation,
            GamepadCommand::Link {
                id:     initial[2].id,
                target: initial[0].id,
            }
        )
        .is_err()
    );
}

#[test]
fn editions_follow_the_controller_across_transports_and_never_the_model() {
    let mut list = devices();
    let mut one = pad("usb1", Some("AABBCC000001"), Transport::Usb, Some("ZE"));
    one.pad.firmware = Some("0630".into());
    one.pad.battery = Some(device_core::gamepad::Battery {
        level:   100,
        status:  device_core::gamepad::ChargeStatus::Full,
        updated: 123,
    });
    let two = pad("usb2", Some("AABBCC000002"), Transport::Usb, Some("01"));
    let three = pad("bt3", Some("AABBCC000003"), Transport::Bluetooth, None);
    list.update(vec![one.clone(), two.clone(), three.clone()], list.book.clone());
    let before = list.state.devices.clone();
    assert_eq!(before.len(), 3);
    assert!(before.iter().all(|p| p.model == Model::DualSense && !p.temporary));
    assert_eq!(before[0].name, "DualSense 无线控制器 《原神》限定版");
    assert_eq!(before[0].battery.unwrap().level, 100);
    assert_eq!(before[1].edition.as_deref(), Some("午夜黑"));
    assert_eq!(before[2].edition, None);
    let config = serde_json::to_string(&list.book).unwrap();
    assert!(!config.contains("AABBCC"));
    assert!(!config.contains("usb1"));
    let bt = pad("bt1", Some("AABBCC000001"), Transport::Bluetooth, None);
    list.update(vec![one, two.clone(), bt.clone(), three.clone()], list.book.clone());
    assert_eq!(list.state.devices, before);
    list.update(vec![two, three, bt], serde_json::from_str(&config).unwrap());
    let after = &list.state.devices;
    assert_eq!(after[0].id, before[0].id);
    assert_eq!(after[0].name, before[0].name);
    assert_ne!(after[0].generation, before[0].generation);
    assert_eq!(after[0].transport, Transport::Bluetooth);
    assert_eq!(after[0].firmware.as_deref(), Some("0630"));
    assert!(after.iter().all(|pad| pad.battery.is_none()));
    assert!(after[1..].iter().all(|pad| pad.firmware.is_none()));
    assert_eq!(after[1..], before[1..]);
    assert!(
        list.command(
            before[0].generation,
            GamepadCommand::Rename {
                id:   1,
                name: "过期".into(),
            }
        )
        .is_err()
    );
}

#[test]
fn product_names_are_per_device_and_follow_the_latest_reading_independently_of_aliases() {
    let mut list = devices();
    let mut first = pad("usb", Some("one"), Transport::Usb, Some("ZE"));
    first.pad.product_name = Some("DualSense Wireless Controller".into());
    let other = pad("bt2", Some("two"), Transport::Bluetooth, None);
    list.update(vec![first, other], list.book.clone());
    assert_eq!(list.state.devices[0].name, "DualSense 无线控制器 《原神》限定版");
    assert_eq!(list.state.devices[1].name, "DualSense 无线控制器");
    assert!(list.state.devices[1].product_name.is_none());
    let mut config = serde_json::to_value(&list.book).unwrap();
    config["records"][1].as_object_mut().unwrap().remove("product_name");
    config["records"][0]["alias"] = "客厅".into();
    list.update(vec![], serde_json::from_value(config).unwrap());
    assert_eq!(
        list.state.devices[0].product_name.as_deref(),
        Some("DualSense Wireless Controller")
    );
    assert_eq!(list.state.devices[0].name, "客厅");
    let mut bt = pad("bt", Some("one"), Transport::Bluetooth, None);
    list.update(vec![bt.clone()], list.book.clone());
    assert_eq!(
        list.state.devices[0].product_name.as_deref(),
        Some("DualSense Wireless Controller")
    );
    bt.pad.product_name = Some("Wireless Controller".into());
    list.update(vec![bt], list.book.clone());
    assert_eq!(
        list.state.devices[0].product_name.as_deref(),
        Some("Wireless Controller")
    );
    assert_eq!(list.state.devices[0].edition.as_deref(), Some("《原神》限定版"));
    assert_eq!(list.state.devices[0].name, "客厅");
    list.command(
        list.state.devices[0].generation,
        GamepadCommand::Rename {
            id:   1,
            name: String::new(),
        },
    )
    .unwrap();
    assert_eq!(list.state.devices[0].name, "DualSense 无线控制器 《原神》限定版");
    list.update(vec![], list.book.clone());
    assert_eq!(list.state.devices[0].name, "DualSense 无线控制器 《原神》限定版");
}

#[test]
fn default_names_only_append_limited_editions_once_and_number_identical_products() {
    let mut list = devices();
    let mut limited = pad("one", Some("one"), Transport::Usb, Some("ZE"));
    limited.pad.product_name = Some("DualSense Wireless Controller 《原神》限定版".into());
    let mut standard = pad("two", Some("two"), Transport::Usb, Some("01"));
    standard.pad.product_name = Some("DualSense Wireless Controller".into());
    let mut third = pad("three", Some("three"), Transport::Usb, Some("30"));
    third.pad.product_name = standard.pad.product_name.clone();
    let mut xbox = pad("four", Some("four"), Transport::Bluetooth, None);
    xbox.pad.model = Model::XboxSeries;
    xbox.pad.product_name = Some("Xbox Wireless Controller".into());
    let mut other = pad("five", Some("five"), Transport::Usb, None);
    other.pad.model = Model::XboxSeries;
    other.pad.product_name = Some("Controller (Xbox One For Windows)".into());
    list.update(vec![limited, standard, third, xbox, other], list.book.clone());
    let names: Vec<_> = list.state.devices.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "DualSense 无线控制器 《原神》限定版",
            "DualSense 无线控制器",
            "DualSense 无线控制器 PlayStation 30 周年纪念版",
            "Xbox Series X/S 无线控制器",
            "Xbox Series X/S 无线控制器 2",
        ]
    );
    list.update(vec![], list.book.clone());
    for (pad, raw) in list.state.devices[3..]
        .iter()
        .zip(["Xbox Wireless Controller", "Controller (Xbox One For Windows)"])
    {
        assert_eq!(pad.product_name.as_deref(), Some(raw));
        assert_eq!(pad.default_name(), "Xbox Series X/S 无线控制器");
    }
}

#[test]
fn missing_conflicting_or_invalid_identities_do_not_disable_detection() {
    let mut list = devices();
    let pads = vec![
        pad("a", Some("duplicated"), Transport::Usb, Some("ZZ")),
        pad("b", Some("duplicated"), Transport::Usb, None),
        pad("c", None, Transport::Bluetooth, None),
    ];
    list.update(pads.clone(), list.book.clone());
    assert!(list.book.records.is_empty());
    let before = list.state.devices.clone();
    assert_eq!(before.len(), 3);
    assert!(
        before
            .iter()
            .all(|p| p.temporary && p.connection == Connection::Online && p.edition.is_none())
    );
    assert_ne!(before[0].name, before[1].name);
    assert!(before[0].error.is_some());
    list.update(pads, list.book.clone());
    assert_eq!(list.state.devices, before);
    list.config_error = Some("原文件无效".into());
    list.update(
        vec![pad("x", Some("new"), Transport::Usb, Some("ZE"))],
        list.book.clone(),
    );
    assert!(list.book.records.is_empty());
    assert!(list.state.devices[0].temporary);
    assert!(list.state.devices[0].edition.is_some());
}

#[test]
fn reusing_a_port_invalidates_only_the_old_reading_and_pending_edits() {
    let mut list = devices();
    let mut first = pad("port1", Some("a"), Transport::Usb, Some("ZE"));
    let second = pad("port2", Some("b"), Transport::Usb, None);
    list.update(vec![first.clone(), second.clone()], list.book.clone());
    let before = list.state.devices.clone();
    first.arrival += 1;
    first.pad.color_code = None;
    list.update(vec![first, second], list.book.clone());
    assert_ne!(list.state.devices[0].generation, before[0].generation);
    assert_eq!(list.state.devices[0].name, before[0].name);
    assert_eq!(list.state.devices[1], before[1]);
    list.update(vec![], list.book.clone());
    assert!(
        list.state
            .devices
            .iter()
            .all(|p| p.connection == Connection::Missing && p.path.is_empty())
    );
}

#[test]
fn xbox_link_requires_a_matching_offline_peer_and_can_be_removed() {
    let mut list = devices();
    let mut usb = pad("one", Some("usb-a"), Transport::Usb, None);
    let mut bt = pad("two", Some("bt-a"), Transport::Bluetooth, None);
    usb.pad.model = Model::XboxSeries;
    bt.pad.model = Model::XboxSeries;
    usb.pad.firmware = Some("5.23.6.0".into());
    usb.pad.battery = Some(device_core::gamepad::Battery {
        level:   70,
        status:  device_core::gamepad::ChargeStatus::Charging,
        updated: 123,
    });
    list.update(vec![usb.clone(), bt.clone()], list.book.clone());
    let generation = list.state.devices[1].generation;
    list.command(
        generation,
        GamepadCommand::Rename {
            id:   2,
            name: " 一号 ".into(),
        },
    )
    .unwrap();
    let link = GamepadCommand::Link { id: 2, target: 1 };
    assert!(list.command(generation, link.clone()).is_err());
    list.update(vec![bt.clone()], list.book.clone());
    list.command(generation, link).unwrap();
    assert_eq!(list.state.devices.len(), 1);
    assert_eq!(list.state.devices[0].name, "一号");
    assert!(list.state.devices[0].linked);
    assert!(list.state.devices[0].battery.is_none());
    assert!(list.state.devices[0].firmware.is_none());
    bt.pad.firmware = Some("5.17.3202.0".into());
    list.update(vec![bt.clone()], list.book.clone());
    assert_eq!(list.state.devices[0].firmware, bt.pad.firmware);
    list.update(vec![usb.clone(), bt.clone()], list.book.clone());
    assert_eq!(list.state.devices.len(), 1);
    assert_eq!(list.state.devices[0].transport, Transport::Usb);
    assert_eq!(list.state.devices[0].firmware, usb.pad.firmware);
    assert_eq!(list.state.devices[0].battery, usb.pad.battery);
    list.command(list.state.devices[0].generation, GamepadCommand::Unlink { id: 1 })
        .unwrap();
    assert_eq!(list.state.devices.len(), 2);
    assert!(list.state.devices.iter().all(|p| !p.linked));
}

fn series(key: &str, transport: Transport, usb: Option<&str>) -> Endpoint {
    let mut ep = pad(key, Some(key), transport, None);
    ep.pad.model = Model::XboxSeries;
    ep.xbox_usb_identity = usb.map(str::to_owned);
    ep
}

#[test]
fn custom_name_and_image_survive_offline_edits_and_xbox_association() {
    let mut list = devices();
    let usb = series("usb-a", Transport::Usb, None);
    let mut bt = series("bt-a", Transport::Bluetooth, None);
    list.update(vec![usb, bt.clone()], list.book.clone());
    list.update(vec![], list.book.clone());
    let generation = list.state.devices[1].generation;
    let image = DeviceImage {
        file:  format!("{}.webp", "a".repeat(64)),
        cover: true,
    };
    let mut appearance = device_core::Appearance {
        alias: Some("客厅".into()),
        image: Some(image.clone()),
    };
    let command = |appearance| GamepadCommand::Customize { id: 2, appearance };
    list.command(generation, command(appearance.clone())).unwrap();
    appearance.alias = Some("坏\n名称".into());
    assert!(list.command(generation, command(appearance.clone())).is_err());
    appearance.alias = None;
    appearance.image.as_mut().unwrap().file = "../other.png".into();
    assert!(list.command(generation, command(appearance)).is_err());
    let book = serde_json::from_slice(&serde_json::to_vec(&list.book).unwrap()).unwrap();
    bt.xbox_usb_identity = Some("usb-a".into());
    list.update(vec![bt], book);
    let pads = &list.state.devices;
    assert_eq!(pads.len(), 1);
    assert_eq!(pads[0].name, "客厅");
    assert_eq!(pads[0].image, Some(image));
    list.command(
        pads[0].generation,
        GamepadCommand::Customize {
            id:         1,
            appearance: Default::default(),
        },
    )
    .unwrap();
    let pad = &list.state.devices[0];
    assert_eq!(pad.name, pad.default_name());
    assert!(pad.image.is_none());
}

#[test]
fn series_migrates_duplicate_records_and_switches_two_pads_in_opposite_directions() {
    let mut list = devices();
    let a = series("usb-01", Transport::Usb, None);
    let b = series("usb-02", Transport::Usb, None);
    let mut wireless_a = series("bt-a", Transport::Bluetooth, None);
    let mut wireless_b = series("bt-b", Transport::Bluetooth, Some("usb-02"));
    list.update(
        vec![a.clone(), wireless_a.clone(), wireless_b.clone()],
        list.book.clone(),
    );
    assert_eq!(list.state.devices.len(), 3);
    list.book.records[1].alias = Some("客厅".into());
    wireless_a.xbox_usb_identity = Some("usb-01".into());
    list.update(vec![wireless_b.clone(), wireless_a.clone()], list.book.clone());
    let pads = &list.state.devices;
    assert_eq!(pads.len(), 2);
    assert_eq!(
        (pads[0].id, pads[0].path.as_str(), pads[0].name.as_str()),
        (1, "bt-a", "客厅")
    );
    assert_eq!(pads[0].merged_from, Some(2));
    assert!(pads[0].linked);
    assert_eq!((pads[1].id, pads[1].path.as_str()), (3, "bt-b"));
    let data = serde_json::to_string(&list.book).unwrap();
    for key in ["bt-a", "bt-b", "usb-01", "usb-02"] {
        assert!(!data.contains(key));
    }
    list = devices();
    list.update(
        vec![b.clone(), wireless_a.clone()],
        serde_json::from_str(&data).unwrap(),
    );
    assert_eq!(list.state.devices.len(), 2);
    assert_eq!(list.state.devices[0].path, "bt-a");
    assert_eq!(list.state.devices[1].path, "usb-02");
    assert!(list.state.devices.iter().all(|p| p.linked));
    wireless_b.xbox_usb_identity = None;
    list.update(vec![a, wireless_a, wireless_b], list.book.clone());
    let pads = &list.state.devices;
    assert_eq!(pads.len(), 2);
    assert_eq!((pads[0].id, pads[0].path.as_str()), (1, "usb-01"));
    assert_eq!((pads[1].id, pads[1].path.as_str()), (3, "bt-b"));
    list.update(vec![b], list.book.clone());
    assert_eq!(list.state.devices[0].connection, Connection::Missing);
    assert_eq!(list.state.devices[1].connection, Connection::Online);
}

#[test]
fn series_ambiguous_serial_never_picks_a_controller_by_arrival_order() {
    let mut list = devices();
    let usb = series("usb-01", Transport::Usb, None);
    let a = series("bt-a", Transport::Bluetooth, Some("usb-01"));
    let b = series("bt-b", Transport::Bluetooth, Some("usb-01"));
    list.update(vec![usb.clone(), a.clone()], list.book.clone());
    assert_eq!(list.state.devices.len(), 1);
    list.update(vec![b.clone(), a.clone()], list.book.clone());
    assert_eq!(list.state.devices.len(), 3);
    assert!(list.state.devices.iter().all(|p| !p.linked));
    list.update(vec![usb.clone(), b.clone()], list.book.clone());
    assert_eq!(
        list.state
            .devices
            .iter()
            .filter(|p| p.connection == Connection::Online)
            .count(),
        2
    );
    let mut list = devices();
    list.update(vec![usb, a, b], list.book.clone());
    assert_eq!(list.state.devices.len(), 3);
    assert!(list.state.devices.iter().all(|p| !p.linked));
}

#[test]
fn series_late_serial_and_conflicting_aliases_keep_manual_link_available() {
    let mut list = devices();
    let usb = series("usb-01", Transport::Usb, None);
    let mut bt = series("bt-a", Transport::Bluetooth, None);
    list.update(vec![usb.clone()], list.book.clone());
    list.update(vec![bt.clone()], list.book.clone());
    assert_eq!(list.state.devices.len(), 2);
    assert_eq!(list.state.devices[1].connection, Connection::Online);
    list.book.records[0].alias = Some("一号".into());
    list.book.records[1].alias = Some("二号".into());
    bt.xbox_usb_identity = Some("usb-01".into());
    list.update(vec![bt.clone()], list.book.clone());
    assert_eq!(list.state.devices.len(), 2);
    assert!(list.state.devices.iter().all(|p| !p.linked));
    let generation = list.state.devices[1].generation;
    list.command(generation, GamepadCommand::Link { id: 2, target: 1 })
        .unwrap();
    list.update(vec![usb, bt], list.book.clone());
    assert_eq!(list.state.devices.len(), 1);
    assert_eq!(list.state.devices[0].name, "一号");
    assert_eq!(list.state.devices[0].transport, Transport::Usb);
}

#[test]
fn series_changed_serial_invalidates_an_automatic_link_without_moving_the_usb_alias() {
    let mut list = devices();
    let usb = series("usb-01", Transport::Usb, None);
    let mut bt = series("bt-a", Transport::Bluetooth, Some("usb-01"));
    list.update(vec![usb.clone()], list.book.clone());
    list.book.records[0].alias = Some("一号".into());
    list.update(vec![bt.clone()], list.book.clone());
    assert!(list.state.devices[0].linked);
    bt.xbox_usb_identity = Some("usb-02".into());
    list.update(vec![usb, bt], list.book.clone());
    let pads = &list.state.devices;
    assert_eq!(pads.len(), 2);
    assert!(pads.iter().all(|p| p.connection == Connection::Online && !p.linked));
    assert_eq!((pads[0].name.as_str(), pads[0].path.as_str()), ("一号", "usb-01"));
    assert!(pads[1].alias.is_none());
    assert_eq!(pads[1].path, "bt-a");
}

#[test]
fn series_only_reuses_the_verified_controllers_firmware_on_a_wired_handoff() {
    let mut list = devices();
    let mut first = series("bt-a", Transport::Bluetooth, Some("usb-01"));
    let mut second = series("bt-b", Transport::Bluetooth, Some("usb-02"));
    first.pad.firmware = Some("5.23.6.0".into());
    second.pad.firmware = Some("5.17.3202.0".into());
    list.update(vec![first, second], list.book.clone());
    let mut a = series("usb-01", Transport::Usb, None);
    let b = series("usb-02", Transport::Usb, None);
    list.update(vec![b, a.clone()], list.book.clone());
    let pads = &list.state.devices;
    assert_eq!(pads[0].firmware.as_deref(), Some("5.23.6.0"));
    assert_eq!(pads[1].firmware.as_deref(), Some("5.17.3202.0"));
    assert!(pads.iter().all(|p| p.battery.is_none()));
    a.pad.firmware = Some("5.24.0.0".into());
    list.update(vec![a], list.book.clone());
    assert_eq!(list.state.devices[0].firmware.as_deref(), Some("5.24.0.0"));
    assert_eq!(list.state.devices[1].firmware, None);
}

#[test]
fn series_explicit_unlink_persists_and_manual_link_takes_priority() {
    let mut list = devices();
    let usb = series("usb-01", Transport::Usb, None);
    let mut bt = series("bt-a", Transport::Bluetooth, Some("usb-01"));
    list.update(vec![usb.clone()], list.book.clone());
    list.update(vec![bt.clone()], list.book.clone());
    let linked = &list.state.devices[0];
    assert!(linked.linked);
    list.command(linked.generation, GamepadCommand::Unlink { id: linked.id })
        .unwrap();
    let config = serde_json::to_string(&list.book).unwrap();
    list = devices();
    list.update(vec![usb.clone(), bt.clone()], serde_json::from_str(&config).unwrap());
    assert_eq!(list.state.devices.len(), 2);
    assert!(list.state.devices.iter().all(|p| !p.linked));
    list.update(vec![usb], list.book.clone());
    let current = &list.state.devices[1];
    list.command(
        current.generation,
        GamepadCommand::Link {
            id:     current.id,
            target: 1,
        },
    )
    .unwrap();
    bt.xbox_usb_identity = Some("usb-02".into());
    list.update(vec![bt], list.book.clone());
    assert_eq!(list.state.devices.len(), 1);
    assert!(list.state.devices[0].linked);
    assert_eq!(list.state.devices[0].id, 1);
}
