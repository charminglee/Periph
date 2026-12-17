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
    lib = lib.edited(Edit::Automatic(true), None).unwrap();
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
