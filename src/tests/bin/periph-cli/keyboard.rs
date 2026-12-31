use super::*;

#[path = "../../keyboard.rs"]
mod keyboard;

fn command(args: &[&str], state: &KeyboardSnapshot) -> Result<KeyboardCommand> {
    parse(args)?.1.expect("未解析出写入命令").command(state)
}

#[test]
fn queries_filter_snapshot_data_without_a_device() {
    let state = keyboard::snapshot();
    let read = |args: &[&str]| {
        let (query, edit) = parse(args).unwrap();
        assert!(edit.is_none());
        query.result(&state).unwrap()
    };
    assert_eq!(read(&["info"])["active_slot"], 1);
    assert_eq!(read(&["slot", "list"])["names"][3], "板载配置 4");
    assert_eq!(read(&["params", "get"])["polling_hz"], 8000);
    assert_eq!(read(&["actuation", "get", "w"])["keys"].as_object().unwrap().len(), 1);
    assert_eq!(read(&["actuation", "get"])["keys"].as_object().unwrap().len(), 68);
    assert_eq!(read(&["light", "get"])["backlight"]["mode"], 2);
    assert_eq!(read(&["macro", "list"])[7]["slot"], 8);
    assert_eq!(read(&["macro", "get", "m8"])["name"], "M8");
    assert!(matches!(
        parse(&["keymap", "get", "fn"]),
        Ok((KeyboardQuery::Keymap(Layer::Fn), None))
    ));
}

#[test]
fn invalid_targets_and_ambiguous_edits_fail_before_connecting() {
    for args in [
        &["actuation", "get", "F20"][..],
        &["actuation", "set", "W,w", "--travel", "1"],
        &["actuation", "set", "W", "--down", "-1"],
        &["actuation", "set", "W", "--rt", "on", "--rt", "off"],
        &["actuation", "set", "W", "--travel", "0.0001"],
        &["actuation", "set", "W", "--travel", "1e0"],
        &["actuation", "set", "W", "--up"],
        &["actuation", "set", "W", "--bad", "1.50"],
        &["actuation", "deadzone", "--top", "0.16"],
        &["keymap", "get", "mac"],
        &["keymap", "set", "base", "W", "FactoryReset"],
        &["keymap", "reset", "fn", "F24"],
        &["macro", "get", "M0"],
        &["macro", "get", "M9"],
        &["slot", "select", "0"],
        &["slot", "rename", "5", "test"],
        &["params", "set", "sleep", "4"],
        &["params", "set", "polling", "500"],
        &["params", "set", "ai_match", "true"],
        &["params", "set", "display_off", "on"],
        &["light", "backlight", "--mode", "10"],
        &["light", "ambient", "unknown", "--mode", "1"],
        &["light", "logo", "--brightness", "101"],
        &["light", "logo", "--color", "FF00"],
        &["light", "logo"],
        &["macro", "set", "M1", "7", "1", "C"],
        &["macro", "set", "M1", "1", "0", "C"],
        &["macro", "set", "M1", "1", "250", "C"],
        &["macro", "set", "M1", "1", "3", "+C"],
        &["macro", "set", "M1", "1", "3", ""],
        &["macro", "set", "M1", "1", "3", "WheelDown"],
        &["macro", "set", "M1", "1", "3", "100ms C"],
        &["reset"],
    ] {
        assert!(parse(args).is_err(), "{args:?}");
    }
}

#[test]
fn slots_and_parameters_edit_only_the_selected_value() {
    let state = keyboard::snapshot();
    let params = state.data.as_ref().unwrap().params;
    let edit = |args: &[&str]| command(args, &state).unwrap();
    assert_eq!(edit(&["slot", "select", "4"]), KeyboardCommand::SelectSlot(4));
    assert_eq!(
        edit(&["slot", "rename", "2", "竞技"]),
        KeyboardCommand::RenameSlot {
            slot: 2,
            name: "竞技".into(),
        }
    );
    for (name, value, expected) in [
        (
            "win_lock",
            "on",
            vendor_atk::Params {
                win_lock: true,
                ..params
            },
        ),
        (
            "anti_mistouch",
            "off",
            vendor_atk::Params {
                anti_mistouch: false,
                ..params
            },
        ),
        (
            "ai_match",
            "on",
            vendor_atk::Params {
                ai_match: true,
                ..params
            },
        ),
        (
            "polling",
            "2000",
            vendor_atk::Params {
                polling_hz: 2000,
                ..params
            },
        ),
        (
            "nkro",
            "all",
            vendor_atk::Params {
                nkro: Rollover::AllKeys,
                ..params
            },
        ),
        (
            "sleep",
            "30",
            vendor_atk::Params {
                sleep_minutes: Some(30),
                ..params
            },
        ),
    ] {
        assert_eq!(
            edit(&["params", "set", name, value]),
            KeyboardCommand::SetParams(expected)
        );
    }
}

#[test]
fn actuation_changes_only_named_keys_with_exact_micrometers() {
    let state = keyboard::snapshot();
    let original = &state.data.as_ref().unwrap().actuation;
    let args = [
        "actuation",
        "set",
        "a,COMMA",
        "--travel",
        "1.505",
        "--rt",
        "on",
        "--down",
        ".165",
        "--up",
        "0.2",
    ];
    let KeyboardCommand::SetActuation(updated) = command(&args, &state).unwrap() else {
        panic!()
    };
    for (name, key) in &updated.keys {
        if matches!(name.as_str(), "A" | ",") {
            assert!(key.rt);
            assert_eq!((key.travel_um, key.down_um, key.up_um), (1505, 165, 200));
        } else {
            assert_eq!(key, &original.keys[name]);
        }
    }
    let args = ["actuation", "deadzone", "--bottom", "1", "--top", "0.005"];
    let KeyboardCommand::SetActuation(updated) = command(&args, &state).unwrap() else {
        panic!()
    };
    assert_eq!(updated.keys, original.keys);
    assert_eq!((updated.top_deadzone_um, updated.bottom_deadzone_um), (5, 1000));
}

#[test]
fn light_updates_preserve_unselected_settings_and_reject_implicit_zone_overwrites() {
    let mut state = keyboard::snapshot();
    let args = ["light", "ambient", "tr", "--color", "#ff4f00", "--brightness", "25"];
    let KeyboardCommand::SetLight { zone, light } = command(&args, &state).unwrap() else {
        panic!()
    };
    assert_eq!(zone, LightZone::Ambient(5));
    assert_eq!(light.rgb, [255, 79, 0]);
    assert_eq!((light.brightness_percent, light.speed_percent, light.mode), (25, 50, 3));
    let args = ["light", "custom", "WASD", "FF4F00"];
    let KeyboardCommand::SetCustomKeyColors(colors) = command(&args, &state).unwrap() else {
        panic!()
    };
    assert_eq!(colors.len(), 4);
    assert_eq!(colors["S"], [255, 79, 0]);
    let args = ["light", "ambient", "all", "--brightness", "45"];
    assert!(command(&args, &state).is_ok());
    state
        .data
        .as_mut()
        .unwrap()
        .lighting
        .ambient
        .get_mut("TL")
        .unwrap()
        .mode = 0;
    assert!(command(&args, &state).is_err());
    let args = [
        "light",
        "ambient",
        "all",
        "--brightness",
        "45",
        "--speed",
        "20",
        "--color",
        "123456",
        "--colorful",
        "off",
        "--mode",
        "3",
    ];
    assert!(command(&args, &state).is_ok());
}

#[test]
fn keymap_and_macro_edits_use_named_slots_and_protect_offline_state() {
    let mut state = keyboard::snapshot();
    state.macro_names[7] = "复制".into();
    let args = ["macro", "set", "m8", "6", "249", "Ctrl+C"];
    assert_eq!(
        command(&args, &state).unwrap(),
        KeyboardCommand::SaveMacro {
            slot:     8,
            name:     "复制".into(),
            mode:     MacroMode::NoStop,
            count:    249,
            sequence: "Ctrl+C".into(),
        }
    );
    assert_eq!(
        command(&["keymap", "set", "fn", "q", "M8"], &state).unwrap(),
        KeyboardCommand::SetKeyBinding {
            layer: Layer::Fn,
            key:   "Q".into(),
            raw:   [0x77, 7],
        }
    );
    assert_eq!(
        command(&["keymap", "reset", "base"], &state).unwrap(),
        KeyboardCommand::ResetKeymapLayer(Layer::Base)
    );
    let args = ["macro", "clear", "M8"];
    assert!(matches!(command(&args, &state), Ok(KeyboardCommand::SaveMacro { sequence, .. }) if sequence.is_empty()));
    state.connection = Connection::Missing;
    assert!(command(&args, &state).is_err());
}
