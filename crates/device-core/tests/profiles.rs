use device_core::buttons::{Action, Button};
use device_core::macros::{Macro, Playback, Shortcut};
use device_core::profiles::{Edit, Library, Preset, parse_programs, versioned_program};
use device_core::{Readings, Setting};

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
fn single_key_edits_survive_switching_without_overwriting_the_manual_profile() {
    let mut lib = save(&save(&Library::default(), "手动"), "游戏");
    let g = Action::Keyboard(Shortcut::parse("G").unwrap());
    let h = Action::Keyboard(Shortcut::parse("H").unwrap());
    for p in &mut lib.profiles {
        p.preset.bindings.insert(Button::Forward, g);
        p.preset.bindings.insert(Button::Back, Action::Mute);
    }
    let updated = lib
        .edited(
            Edit::Assign {
                profile: Some(2),
                slot: 1,
                button: Button::Forward,
                expected: g,
                action: h,
            },
            None,
        )
        .unwrap();
    assert_eq!(updated.manual, Some(1));
    assert_eq!(updated.revision, lib.revision + 1);
    let manual = updated.edited(Edit::Activate(1), None).unwrap();
    assert_eq!(manual.profile(1).unwrap(), lib.profile(1).unwrap());
    let game = manual.edited(Edit::Activate(2), None).unwrap();
    let mut expected = lib.profile(2).unwrap().clone();
    expected.preset.bindings.insert(Button::Forward, h);
    assert_eq!(game.profile(2).unwrap(), &expected);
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
fn full_path_precedes_exe_and_unmatched_programs_ignore_manual_choice() {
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
    assert!(lib.has_programs());
    assert_eq!(lib.for_program("e:/games/GAME.EXE"), Some(3));
    assert_eq!(lib.for_program(r"C:\game.exe"), Some(2));
    assert_eq!(lib.for_program(r"C:\mygame.exe"), None);
    lib = lib.edited(Edit::Activate(3), None).unwrap();
    assert_eq!(lib.for_program(r"C:\game.exe"), Some(2));
    assert_eq!(lib.for_program(r"C:\explorer.exe"), None);
    for id in [3, 2] {
        lib = lib.edited(Edit::Programs { id, programs: vec![] }, None).unwrap();
    }
    assert!(!lib.has_programs());
    assert_eq!(lib.for_program(r"E:\games\game.exe"), None);
}

#[test]
fn editor_parses_mixed_program_lines_and_keeps_the_input_line_number() {
    let input =
        "  \"C:\\Games\\a.b.exe\" \r\n\r\n  re:\\\\Games\\\\v\\d+\\\\game\\.exe$  \r\nfoo.exe";
    assert_eq!(
        parse_programs(input).unwrap(),
        [
            r"C:\Games\a.b.exe",
            r"re:\\Games\\v\d+\\game\.exe$",
            "foo.exe"
        ]
    );
    assert!(parse_programs("   \r\n  ").unwrap().is_empty());
    let err = parse_programs("foo.exe\n\nre:[").unwrap_err().to_string();
    assert!(
        err.contains("第 3 行") && err.contains("正则表达式"),
        "{err}"
    );
}

#[test]
fn versioned_windows_apps_match_without_claiming_other_executables() {
    let mut lib = save(&save(&Library::default(), "手动"), "工作");
    let pattern = r"re:^C:\\Program Files\\WindowsApps\\OpenAI\.Codex_[0-9]+(?:\.[0-9]+){3}_x64__publisher\\app\\ChatGPT\.exe$";
    lib = lib
        .edited(
            Edit::Programs {
                id: 2,
                programs: vec![pattern.into()],
            },
            None,
        )
        .unwrap();
    assert_eq!(lib.profile(2).unwrap().programs, [pattern]);
    let current =
        r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1212.5555.0_x64__publisher\app\ChatGPT.exe";
    for path in [
        current.to_owned(),
        current
            .replace("26.1212.5555.0", "27.1.23.0")
            .to_uppercase()
            .replace('\\', "/"),
    ] {
        assert_eq!(lib.for_program(&path), Some(2));
    }
    for path in [
        current.replace("publisher", "other"),
        current.replace("Codex", "CodexExtra"),
        current.replace("ChatGPT", "helper"),
        current.replace("OpenAI.", "OpenAI-"),
        current.replace("26.1212", "beta"),
        format!("{current}.exe"),
        r"C:\Other\ChatGPT.exe".to_owned(),
    ] {
        assert_eq!(lib.for_program(&path), None, "{path}");
    }
}

#[test]
fn generated_program_rule_only_relaxes_the_version_number() {
    let mut lib = save(&Library::default(), "桌面");
    for path in [
        r"C:\Program Files\WindowsApps\OpenAI.Codex_1.2.3.4_x64__publisher\app\ChatGPT.exe",
        r"D:\Tools (x86)\name+test\app-1.2.3.4\name.exe",
    ] {
        let rule = versioned_program(path).unwrap();
        lib.profiles[0].programs = vec![rule];
        lib.validate().unwrap();
        assert_eq!(lib.for_program(path), Some(1));
        assert_eq!(lib.for_program(&path.replace("1.2.3.4", "12.13.0.99")), Some(1));
        for other in [
            path.replace("1.2.3.4", "beta"),
            path.replace(".exe", "-helper.exe"),
            path.replace("publisher", "another").replace("name+", "name"),
            format!("{path}.bak"),
        ] {
            assert_eq!(lib.for_program(&other), None, "{other}");
        }
    }
    assert!(versioned_program(r"D:\Games\v1.2.3\game.exe").is_none());
    assert!(versioned_program(r"C:\Apps\app-tools\tool.exe").is_none());
}

#[test]
fn full_path_then_regex_in_profile_order_then_filename() {
    let mut lib = Library::default();
    for name in ["手动", "文件名", "正则一", "正则二", "完整路径"] {
        lib = save(&lib, name);
    }
    for (id, rule) in [
        (2, "game.exe"),
        (3, r"re:\\Games\\v\d+\\game\.exe$"),
        (4, r"re:^E:\\Games\\"),
        (5, r"E:\Games\v1\game.exe"),
    ] {
        lib = lib
            .edited(
                Edit::Programs {
                    id,
                    programs: vec![rule.into()],
                },
                None,
            )
            .unwrap();
    }
    for (path, id) in [
        (r"e:\games\v1\game.exe", 5),
        (r"e:\games\v2\GAME.EXE", 3),
        (r"E:\Games\Test\game.exe", 4),
        (r"E:\Other\game.exe", 2),
    ] {
        assert_eq!(lib.for_program(path), Some(id));
    }
    assert_eq!(lib.for_program(r"E:\Other\app.exe"), None);
    assert_eq!(lib.for_program(r"E:\Games\"), None);
}

#[test]
fn invalid_or_duplicate_patterns_leave_saved_associations_intact() {
    let mut lib = save(&save(&Library::default(), "手动"), "编辑器");
    let original = r"re:\\V\D+\\edit\.exe$";
    lib = lib
        .edited(
            Edit::Programs {
                id: 2,
                programs: vec![original.into()],
            },
            None,
        )
        .unwrap();
    for rule in [
        "re:",
        "re:   ",
        "re:[",
        "re:(?=foo)",
        "re:a{999999999}",
        original,
    ] {
        let err = lib
            .edited(
                Edit::Programs {
                    id: 1,
                    programs: vec!["test.exe".into(), rule.into()],
                },
                None,
            )
            .unwrap_err();
        assert!(err.to_string().contains("第 2 行"), "{err}");
    }
    assert_eq!(lib.for_program(r"C:\Vbeta\edit.exe"), Some(2));
    assert_eq!(lib.for_program(r"C:\V99\edit.exe"), None);
    assert!(lib.profile(1).unwrap().programs.is_empty());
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
