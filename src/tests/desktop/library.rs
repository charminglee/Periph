use device_core::macros::{Macro, Playback, parse_sequence};
use device_core::profiles::Edit;

use super::*;

#[gpui::test]
fn recording_appends_steps_releases_held_keys_and_saves_once(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    click(w, "宏");
    click(w, "new-macro");
    w.update(|window, cx| {
        let ui = view.read(cx);
        let name = ui.macro_name.clone();
        let sequence = ui.sequence.clone();
        name.update(cx, |s, cx| s.set_value("快捷键", window, cx));
        sequence.update(cx, |s, cx| s.set_value("Ctrl+C", window, cx));
    });
    w.run_until_parked();
    click(w, "record");
    let key = w.update(|window, cx| {
        let ui = view.read(cx);
        assert!(ui.recording.is_some());
        assert!(ui.capture_focus.is_focused(window));
        Keystroke::parse_with_os("a", cx.platform_info().os).unwrap()
    });
    for is_held in [false, true] {
        w.simulate_event(KeyDownEvent {
            keystroke: key.clone(),
            is_held,
            prefer_character_input: false,
        });
    }
    w.simulate_keystrokes("escape");
    w.simulate_event(KeyUpEvent { keystroke: key });
    w.update(|_, cx| assert!(view.read(cx).recording.is_none()));
    assert!(commands.try_recv().is_err());
    click(w, "save-macro");
    let (
        _,
        Command::Edit {
            revision: 5,
            edit: Edit::SaveMacro(recorded),
        },
    ) = commands.try_recv().unwrap()
    else {
        panic!("未收到保存宏命令");
    };
    assert_eq!(recorded.id, 0);
    assert_eq!(recorded.name, "快捷键");
    assert_eq!(recorded.playback, Playback::Once);
    assert!(parse_sequence(&recorded.sequence).is_ok());
    let tokens = recorded
        .sequence
        .split_whitespace()
        .filter(|t| !t.ends_with("ms"))
        .collect::<Vec<_>>();
    assert_eq!(tokens, ["Ctrl+C", "+A", "-A"]);
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn profile_overwrite_closes_on_cancel_or_library_revision_change(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    click(w, "配置文件");
    click(w, "overwrite");
    w.update(|window, cx| assert!(nyui::has_dialog(window, cx)));
    click(w, "library-edit-cancel");
    w.update(|window, cx| assert!(!nyui::has_dialog(window, cx)));
    assert!(commands.try_recv().is_err());
    click(w, "overwrite");
    w.update(|window, cx| {
        assert!(nyui::has_dialog(window, cx));
        view.update(cx, |ui, cx| {
            let mut state = ui.state.clone();
            Arc::make_mut(&mut state.library).revision += 1;
            ui.sync(state, false, window, cx);
        });
        assert!(!nyui::has_dialog(window, cx));
    });
    w.run_until_parked();
    assert!(w.debug_bounds("library-edit-confirm").is_none());
    assert!(commands.try_recv().is_err());
    click(w, "overwrite");
    click(w, "library-edit-confirm");
    let (
        _,
        Command::Edit {
            revision: 6,
            edit: Edit::Capture { id: Some(1), name },
        },
    ) = commands.try_recv().unwrap()
    else {
        panic!("未收到最新版本的覆盖配置命令");
    };
    assert_eq!(name, "默认桌面");
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn local_macro_delete_requires_confirmation_even_after_escape(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            let mut state = ui.state.clone();
            let library = Arc::make_mut(&mut state.library);
            library.revision += 1;
            library.macros.push(Macro {
                id:       6,
                name:     "复制".into(),
                playback: Playback::Once,
                sequence: "Ctrl+C".into(),
            });
            ui.sync(state, false, window, cx);
        });
    });
    w.run_until_parked();
    click(w, "宏");
    click(w, "delete-macro");
    w.update(|window, cx| assert!(nyui::has_dialog(window, cx)));
    w.simulate_keystrokes("escape");
    w.update(|window, cx| assert!(!nyui::has_dialog(window, cx)));
    assert!(commands.try_recv().is_err());
    click(w, "delete-macro");
    click(w, "library-edit-confirm");
    assert!(matches!(
        commands.try_recv(),
        Ok((
            _,
            Command::Edit {
                revision: 6,
                edit:     Edit::DeleteMacro(6),
            }
        ))
    ));
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn multiline_editors_accept_keyboard_input_and_preserve_drafts_across_pages(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    click(w, "宏");
    click(w, "宏步骤");
    w.simulate_input("Ctrl+C");
    w.simulate_keystrokes("enter");
    w.simulate_input("Ctrl+V");
    click(w, "配置文件");
    assert!(w.debug_bounds("auto-profile").is_none());
    assert!(w.debug_bounds("前台程序关联说明").is_some());
    click(w, "关联程序");
    let path = format!(r"C:\Program Files\{}game.exe", r"Long Directory Name\".repeat(9));
    w.simulate_input(&path);
    w.update(|window, cx| {
        window.render_frame(cx);
        assert!(view.read(cx).programs.read(cx).scroll_offset().x < px(0.));
    });
    w.simulate_keystrokes("enter");
    w.simulate_input("edit.exe");
    w.update(|window, cx| {
        window.render_frame(cx);
        let programs = view.read(cx).programs.read(cx);
        assert_eq!(
            programs.row_bounds(0).unwrap().size.height,
            programs.row_bounds(1).unwrap().size.height
        );
    });
    click(w, "宏");
    w.update(|_, cx| {
        let ui = view.read(cx);
        assert_eq!(ui.sequence.read(cx).value(), "Ctrl+C\nCtrl+V");
        assert_eq!(ui.programs.read(cx).value().as_str(), format!("{path}\nedit.exe"));
    });
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn inline_rename_targets_its_row_and_keeps_the_program_draft(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    click(w, "配置文件");
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            let mut state = ui.state.clone();
            let library = Arc::make_mut(&mut state.library);
            library.revision += 1;
            library.profiles.push(Profile {
                id:       2,
                name:     "游戏".into(),
                programs: vec![],
                preset:   Default::default(),
            });
            ui.sync(state, false, window, cx);
            ui.load_profile(Some(1), window, cx);
        });
    });
    click(w, "关联程序");
    w.simulate_input("edit.exe");
    assert!(w.debug_bounds("rename").is_none());
    click(w, "rename-profile-2");
    click(w, "cancel-rename");
    assert!(commands.try_recv().is_err());
    click(w, "rename-profile-2");
    w.simulate_input("新名称");
    w.simulate_keystrokes("enter");
    w.run_until_parked();
    assert!(matches!(
        commands.try_recv(),
        Ok((_, Command::Edit { edit: Edit::Rename { id: 2, name }, .. })) if name == "新名称"
    ));
    w.update(|_, cx| {
        let ui = view.read(cx);
        assert_eq!(ui.profile_id, Some(1));
        assert_eq!(ui.programs.read(cx).value(), "edit.exe");
    });
}

#[gpui::test]
fn help_icons_follow_their_library_headings(cx: &mut TestAppContext) {
    let (_, w, _) = setup(cx);
    w.simulate_resize(size(px(870.), px(610.)));
    click(w, "配置文件");
    for (heading, help) in [
        ("本地配置", "本地配置说明"),
        ("鼠标板载配置", "板载配置说明"),
        ("前台程序关联", "前台程序关联说明"),
        ("本地宏列表", "宏步骤说明"),
    ] {
        if heading == "本地宏列表" {
            click(w, "宏");
        }
        let title = w.debug_bounds(heading).unwrap();
        let icon = w.debug_bounds(help).unwrap();
        assert_eq!(icon.left() - title.right(), px(4.), "{heading}");
        assert!((icon.center().y - title.center().y).abs() <= px(1.));
    }
}
