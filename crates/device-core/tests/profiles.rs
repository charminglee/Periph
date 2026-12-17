use device_core::{
    Readings, Setting,
    buttons::{Action, Button},
    macros::{Macro, Playback},
    profiles::{Edit, Library, Preset},
};

fn save(lib: &Library, name: &str) -> Library {
    lib.edited(
        Edit::Capture {
            name: name.into(),
            id: None,
        },
        Some(Preset {
            settings: vec![Setting::Polling(500)],
            ..Default::default()
        }),
    )
    .unwrap()
}

#[test]
fn only_meaningful_settings_are_saved() {
    let r = Readings {
        polling: Some(500),
        battery: Some(36),
        charging: Some(true),
        updated: Some(166),
        ..Default::default()
    };
    assert_eq!(r.settings(), [Setting::Polling(500)]);
    let mut preset = Preset {
        settings: r.settings(),
        ..Default::default()
    };
    preset.settings.push(Setting::Polling(125));
    assert!(preset.validate(&[]).is_err());
    preset.settings = vec![Setting::LowPower(13)];
    assert!(preset.validate(&[]).is_err());
    assert!(Action::Disabled.validate(Button::Left).is_err());
    assert!(Action::Mouse(Button::Dpi).validate(Button::Back).is_err());
    assert!(
        Action::Keyboard(device_core::macros::Shortcut::parse("Ctrl+Z").unwrap())
            .validate(Button::Back)
            .is_ok()
    );
}

#[test]
fn full_path_precedes_exe_and_unmatched_programs_restore_manual_choice() {
    let mut lib = save(
        &save(&save(&Library::default(), "手动"), "按名称"),
        "按路径",
    );
    assert_eq!(lib.manual, Some(1));
    for (id, program) in [(2, "Game.exe"), (3, r"E:\Games\game.exe")] {
        lib = lib
            .edited(
                Edit::Programs {
                    id,
                    programs: vec![program.into()],
                },
                None,
            )
            .unwrap();
    }
    assert!(
        lib.edited(
            Edit::Programs {
                id: 1,
                programs: vec!["GAME.EXE".into()]
            },
            None
        )
        .is_err()
    );
    assert!(
        lib.edited(
            Edit::Programs {
                id: 1,
                programs: vec!["*.exe".into()]
            },
            None
        )
        .is_err()
    );
    assert_eq!(lib.for_program(r"e:\games\GAME.EXE"), None);
    lib = lib.edited(Edit::Automatic(Some(1)), None).unwrap();
    assert_eq!(lib.for_program("e:/games/GAME.EXE"), Some(3));
    assert_eq!(lib.for_program(r"C:\game.exe"), Some(2));
    assert_eq!(lib.for_program(r"C:\mygame.exe"), Some(1));
    lib = lib.edited(Edit::Activate(3), None).unwrap();
    assert_eq!(lib.for_program(r"C:\explorer.exe"), Some(3));
}

#[test]
fn edits_are_atomic_and_keep_stable_references() {
    let new_macro = Macro {
        id: 0,
        name: "连点".into(),
        sequence: "M1 50ms".into(),
        playback: Playback::Hold,
    };
    let mut lib = Library::default()
        .edited(Edit::SaveMacro(new_macro), None)
        .unwrap();
    let mut preset = Preset::default();
    preset.bindings.insert(Button::Back, Action::Macro(1));
    lib = lib
        .edited(
            Edit::Capture {
                id: None,
                name: "桌面".into(),
            },
            Some(preset),
        )
        .unwrap();
    assert!(lib.edited(Edit::DeleteMacro(1), None).is_err());
    assert!(
        lib.edited(
            Edit::Rename {
                id: 2,
                name: " ".into()
            },
            None
        )
        .is_err()
    );
    assert_eq!(lib.profile(2).unwrap().name, "桌面");
    lib = lib
        .edited(
            Edit::Programs {
                id: 2,
                programs: vec!["calc.exe".into()],
            },
            None,
        )
        .unwrap();
    lib = lib
        .edited(
            Edit::Duplicate {
                id: 2,
                name: "副本".into(),
            },
            None,
        )
        .unwrap();
    assert_eq!(
        lib.profile(2).unwrap().preset,
        lib.profile(4).unwrap().preset
    );
    assert!(lib.profile(4).unwrap().programs.is_empty());
    assert!(lib.edited(Edit::Delete(2), None).is_err());
    lib = lib
        .edited(Edit::Delete(4), None)
        .unwrap()
        .edited(Edit::Delete(2), None)
        .unwrap();
    lib = lib.edited(Edit::DeleteMacro(1), None).unwrap();
    assert!(lib.macros.is_empty() && lib.profiles.is_empty() && lib.manual.is_none());
}

#[test]
fn macro_link_requires_both_stored_content_and_playback_mode() {
    let lib = Library::default()
        .edited(
            Edit::SaveMacro(Macro {
                id: 0,
                name: "按住".into(),
                playback: Playback::Hold,
                sequence: "M1".into(),
            }),
            None,
        )
        .unwrap();
    let mut board = device_core::buttons::Board::default();
    board.local_macros.insert(98, 1);
    assert_eq!(
        lib.linked_macro(&board, Action::OnboardMacro(98, Playback::Hold))
            .unwrap()
            .id,
        1
    );
    assert!(
        lib.linked_macro(&board, Action::OnboardMacro(98, Playback::Once))
            .is_none()
    );
    assert!(
        lib.linked_macro(&board, Action::OnboardMacro(99, Playback::Hold))
            .is_none()
    );
}

#[test]
fn incomplete_device_readings_do_not_erase_a_saved_profile() {
    let mut lib = save(&Library::default(), "个人");
    let mut preset = lib.profiles[0].preset.clone();
    preset.bindings.insert(Button::Back, Action::DpiDown);
    preset.lighting = Some(Default::default());
    let edit = Edit::Capture {
        id: Some(1),
        name: "个人".into(),
    };
    lib = lib.edited(edit.clone(), Some(preset.clone())).unwrap();
    for i in 0..3 {
        let mut partial = preset.clone();
        match i {
            0 => partial.settings.clear(),
            1 => partial.bindings.clear(),
            _ => partial.lighting = None,
        }
        assert!(lib.edited(edit.clone(), Some(partial)).is_err());
    }
    assert_eq!(lib.profile(1).unwrap().preset, preset);
    preset.settings[0] = Setting::Polling(125);
    assert!(lib.edited(edit, Some(preset)).is_ok());
}

#[test]
fn a_scroll_binding_cannot_turn_into_a_hold_macro() {
    let mut m = Macro {
        id: 0,
        name: "滚动".into(),
        playback: Playback::Once,
        sequence: "M1".into(),
    };
    let lib = Library::default()
        .edited(Edit::SaveMacro(m.clone()), None)
        .unwrap();
    let mut preset = Preset::default();
    preset.bindings.insert(Button::WheelUp, Action::Macro(1));
    let lib = lib
        .edited(
            Edit::Capture {
                id: None,
                name: "滚轮".into(),
            },
            Some(preset),
        )
        .unwrap();
    m.id = 1;
    m.playback = Playback::Hold;
    assert!(lib.edited(Edit::SaveMacro(m), None).is_err());
    assert_eq!(lib.macros[0].playback, Playback::Once);
    assert!(
        Action::OnboardMacro(8, Playback::Hold)
            .validate(Button::WheelDown)
            .is_err()
    );
}

#[test]
fn previous_local_profile_wraps_by_display_order_and_skips_deleted_ids() {
    let empty = Library::default();
    assert_eq!(empty.previous_profile(None), None);
    let first = save(&empty, "日常");
    assert_eq!(first.previous_profile(None), None);
    let edited = first
        .edited(
            Edit::Rename {
                id: 1,
                name: "默认".into(),
            },
            None,
        )
        .unwrap();
    let library = save(&save(&save(&edited, "应用 A"), "旧副本"), "应用 B")
        .edited(Edit::Delete(4), None)
        .unwrap();
    assert_eq!(library.previous_profile(None), Some(5));
    assert_eq!(library.previous_profile(Some(5)), Some(3));
    assert_eq!(library.previous_profile(Some(3)), Some(1));
    assert_eq!(library.previous_profile(Some(1)), Some(5));
    assert_eq!(library.previous_profile(Some(4)), None);
}
