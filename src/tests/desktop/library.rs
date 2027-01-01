use device_core::macros::{Macro, Playback, parse_sequence};
use device_core::profiles::Edit;

use super::*;
use crate::{RequestKind, Update};

#[gpui::test]
fn overview_and_device_row_follow_profile_restoration(cx: &mut TestAppContext) {
    let (view, w, _commands) = setup(cx);
    w.simulate_accessibility_activation();
    for restoring in [true, false] {
        let mut state = online();
        state.restoring_profile = restoring;
        if restoring {
            state.current_profile = None;
        } else {
            state.generation += 1;
        }
        w.update(|window, cx| {
            view.update(cx, |ui, cx| {
                ui.sync(state, false, window, cx);
                cx.notify();
            });
        });
        w.run_until_parked();
        w.update(|window, _| {
            let tree = window.debug_a11y_tree_json().unwrap();
            assert!(!tree.contains("未启用配置"));
            let name = if restoring {
                "正在恢复配置…"
            } else {
                "默认桌面"
            };
            assert!(tree.contains(&format!(" · {name} · ")));
            let tree: serde_json::Value = serde_json::from_str(&tree).unwrap();
            let button = tree["nodes"]
                .as_object()
                .unwrap()
                .values()
                .find(|node| node["aria"]["label"] == "默认桌面")
                .unwrap();
            assert_eq!(button["aria"]["toggled"], if restoring { "False" } else { "True" });
        });
    }
}

#[gpui::test]
fn macro_steps_validate_as_typed_and_quick_edits_can_be_undone(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    w.simulate_resize(size(px(870.), px(610.)));
    click(w, "宏");
    click(w, "new-macro");
    click(w, "宏步骤输入框");
    w.simulate_input("+Ctrl");
    w.run_until_parked();
    assert!(w.debug_bounds("steps-invalid").is_some());
    w.simulate_input(" -Ctrl");
    w.simulate_keystrokes("enter");
    click(w, "insert-Ctrl+C");
    click(w, "insert-150ms");
    click(w, "insert-M1");
    click(w, "insert-WheelDown");
    let expected = "+Ctrl -Ctrl\nCtrl+C 150ms M1 WheelDown";
    w.update(|_, cx| assert_eq!(view.read(cx).sequence.read(cx).value(), expected));
    assert!(w.debug_bounds("steps-invalid").is_none());
    assert!(w.debug_bounds("steps-valid").is_some());
    click(w, "clear-sequence");
    w.update(|_, cx| assert!(view.read(cx).sequence.read(cx).value().is_empty()));
    assert!(w.debug_bounds("steps-valid").is_none());
    click(w, "宏步骤输入框");
    w.simulate_keystrokes("ctrl-z");
    w.update(|_, cx| assert_eq!(view.read(cx).sequence.read(cx).value(), expected));
    w.simulate_keystrokes("ctrl-z");
    w.update(|_, cx| assert_eq!(view.read(cx).sequence.read(cx).value(), "+Ctrl -Ctrl\nCtrl+C 150ms M1"));
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn repeat_count_is_validated_and_preserved_across_mode_changes(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    w.simulate_resize(size(px(870.), px(610.)));
    click(w, "宏");
    click(w, "new-macro");
    w.update(|window, cx| {
        view.read(cx)
            .macro_name
            .clone()
            .update(cx, |name, cx| name.focus(window, cx));
    });
    w.simulate_input("测试重复");
    click(w, "insert-M1");
    click(w, "macro-playback-segment-1");
    for invalid in ["1", "256"] {
        click(w, "repeat-count");
        w.simulate_keystrokes("ctrl-a");
        w.simulate_input(invalid);
        click(w, "save-macro");
        assert!(commands.try_recv().is_err());
    }
    click(w, "repeat-count");
    w.simulate_keystrokes("ctrl-a");
    w.simulate_input("255");
    click(w, "macro-playback-segment-2");
    assert!(w.debug_bounds("repeat-count").is_none());
    click(w, "macro-playback-segment-1");
    click(w, "save-macro");
    assert!(matches!(
        commands.try_recv(),
        Ok((
            _,
            Command::Edit {
                edit: Edit::SaveMacro(Macro {
                    playback: Playback::Repeat(255),
                    ..
                }),
                ..
            }
        ))
    ));
}

#[gpui::test]
fn inline_recording_captures_only_the_recording_area_at_minimum_size(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    w.simulate_resize(size(px(870.), px(610.)));
    click(w, "宏");
    click(w, "new-macro");
    click(w, "insert-M2");
    click(w, "record");
    let area = w.debug_bounds("record-area").unwrap();
    let editor = w.debug_bounds("宏步骤输入框").unwrap();
    assert!(w.debug_bounds("macro-playback").unwrap().bottom() < area.top());
    assert!(area.bottom() < editor.top() && editor.size.height >= px(120.));
    assert!(w.debug_bounds("insert-Ctrl+C").unwrap().bottom() < px(610.));
    click(w, "record-area");
    side_button(w, Back, "record-area");
    side_button(w, Forward, "record-area");
    side_button(w, Back, "设备概览");
    click(w, "stop-record");
    side_button(w, Back, "设备概览");
    w.update(|_, cx| assert_eq!(view.read(cx).page, 0));
    side_button(w, Forward, "设备概览");
    assert!(w.debug_bounds("back-macros").is_some());
    w.update(|_, cx| {
        let ui = view.read(cx);
        assert!(ui.recording.is_none());
        let value = ui.sequence.read(cx).value();
        let tokens: Vec<_> = value.split_whitespace().filter(|s| !s.ends_with("ms")).collect();
        assert_eq!(tokens, ["M2", "+M1", "-M1", "+M4", "-M4", "+M5", "-M5"]);
        assert!(parse_sequence(&value).is_ok());
    });
    assert!(w.debug_bounds("record-area").is_none());
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn recording_appends_steps_releases_held_keys_and_saves_once(cx: &mut TestAppContext) {
    let (events, updates) = async_channel::unbounded();
    let (view, w, mut commands) = setup_with_updates(cx, updates);
    click(w, "宏");
    assert!(w.debug_bounds("record").is_none());
    assert!(w.debug_bounds("empty-new-macro").is_none());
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
    let mut state = online();
    state.library = Arc::new(state.library.edited(Edit::SaveMacro(recorded), None).unwrap());
    events.try_send(Update::State(state.clone())).unwrap();
    w.run_until_parked();
    w.update(|_, cx| assert_eq!(view.read(cx).editing_macro, Some(0)));
    events
        .try_send(Update::Result(state, Ok("已保存".into()), RequestKind::SaveMacro(0)))
        .unwrap();
    w.run_until_parked();
    assert!(w.debug_bounds("macro-6").is_some());
    assert!(w.debug_bounds("save-macro").is_none());
}

#[gpui::test]
fn existing_macro_stays_open_on_failure_and_returns_to_the_grid_after_retry(cx: &mut TestAppContext) {
    let (events, updates) = async_channel::unbounded();
    let (view, w, mut commands) = setup_with_updates(cx, updates);
    let mut state = online();
    let m = Macro {
        id:       0,
        name:     "复制".into(),
        sequence: "Ctrl+C".into(),
        playback: Playback::Once,
    };
    state.library = Arc::new(state.library.edited(Edit::SaveMacro(m), None).unwrap());
    events.try_send(Update::State(state.clone())).unwrap();
    click(w, "宏");
    click(w, "macro-6");
    click(w, "insert-150ms");
    click(w, "save-macro");
    let (
        _,
        Command::Edit {
            edit: Edit::SaveMacro(edited),
            ..
        },
    ) = commands.try_recv().unwrap()
    else {
        panic!("未收到保存宏命令");
    };
    assert_eq!(edited.id, 6);
    events
        .try_send(Update::Result(
            state.clone(),
            Err("保存失败".into()),
            RequestKind::SaveMacro(6),
        ))
        .unwrap();
    w.run_until_parked();
    w.update(|_, cx| {
        let ui = view.read(cx);
        assert_eq!(ui.editing_macro, Some(6));
        assert_eq!(ui.sequence.read(cx).value(), "Ctrl+C 150ms");
    });
    click(w, "save-macro");
    assert!(matches!(commands.try_recv(), Ok((_, Command::Edit { edit: Edit::SaveMacro(m), .. })) if m == edited));
    state.library = Arc::new(state.library.edited(Edit::SaveMacro(edited), None).unwrap());
    events
        .try_send(Update::Result(state, Ok("已保存".into()), RequestKind::SaveMacro(6)))
        .unwrap();
    w.run_until_parked();
    assert!(w.debug_bounds("macro-6").is_some());
    assert!(w.debug_bounds("back-macros").is_none());
    click(w, "macro-6");
    w.update(|_, cx| assert_eq!(view.read(cx).sequence.read(cx).value(), "Ctrl+C 150ms"));
}

#[gpui::test]
fn macro_cards_reflow_and_open_the_selected_editor(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            let mut state = ui.state.clone();
            let library = Arc::make_mut(&mut state.library);
            library.revision = 8;
            state.board.macro_space = Some(4096);
            for id in 6..=8 {
                library.macros.push(Macro {
                    id,
                    name: format!("{} {id}", "长名称".repeat(10)),
                    sequence: "Ctrl+C 150ms\nCtrl+V ".repeat(30),
                    playback: Playback::Repeat(id as u8),
                });
            }
            ui.sync(state, false, window, cx);
            cx.notify();
        });
    });
    click(w, "宏");
    assert!(w.debug_bounds("clean-macros").is_none());
    let first = w.debug_bounds("macro-6").unwrap();
    let second = w.debug_bounds("macro-7").unwrap();
    let third = w.debug_bounds("macro-8").unwrap();
    assert_eq!(first.top(), second.top());
    assert_eq!(second.left() - first.right(), px(14.));
    assert_eq!(third.top() - first.bottom(), px(14.));
    let delete = w.debug_bounds("delete-macro-6").unwrap();
    assert_eq!(first.right() - delete.right(), px(21.));
    assert_eq!(delete.top() - first.top(), px(19.));
    assert_eq!(first.size, third.size);
    w.simulate_resize(size(px(870.), px(610.)));
    w.run_until_parked();
    let first = w.debug_bounds("macro-6").unwrap();
    let second = w.debug_bounds("macro-7").unwrap();
    assert_eq!(second.top() - first.bottom(), px(14.));
    assert_eq!(first.left(), second.left());
    assert_eq!(second.right(), px(852.));
    click(w, "macro-7");
    assert!(w.debug_bounds("macro-6").is_none());
    let editor = w.debug_bounds("宏步骤输入框").unwrap();
    assert!(editor.size.width > px(560.) && editor.bottom() < px(610.));
    let options = w.debug_bounds("macro-playback").unwrap();
    let count = w.debug_bounds("repeat-count").unwrap();
    assert!(options.right() < count.left() && count.right() <= editor.right());
    assert!(w.debug_bounds("titlebar-drag").unwrap().right() <= w.debug_bounds("delete-macro-7").unwrap().left());
    w.simulate_resize(size(px(1040.), px(840.)));
    w.run_until_parked();
    assert!(w.debug_bounds("宏步骤输入框").unwrap().size.height > editor.size.height);
    click(w, "save-macro");
    assert!(matches!(
        commands.try_recv(),
        Ok((
            _,
            Command::Edit {
                revision: 8,
                edit:     Edit::SaveMacro(Macro {
                    id: 7,
                    playback: Playback::Repeat(7),
                    ..
                }),
            }
        ))
    ));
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
    click(w, "delete-macro-6");
    assert!(w.debug_bounds("back-macros").is_none());
    w.update(|window, cx| assert!(nyui::has_dialog(window, cx)));
    w.simulate_keystrokes("escape");
    w.update(|window, cx| assert!(!nyui::has_dialog(window, cx)));
    assert!(commands.try_recv().is_err());
    click(w, "macro-6");
    click(w, "delete-macro-6");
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
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            let mut state = ui.state.clone();
            state.library = Arc::new(state.library.edited(Edit::DeleteMacro(6), None).unwrap());
            ui.pending = false;
            ui.sync(state, false, window, cx);
            cx.notify();
        })
    });
    w.run_until_parked();
    assert!(w.debug_bounds("back-macros").is_none());
    assert!(w.debug_bounds("new-macro").is_some());
    assert!(w.debug_bounds("empty-new-macro").is_none());
}

#[gpui::test]
fn macro_draft_survives_program_autosave_and_long_paths_expand_in_place(cx: &mut TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let (view, w, mut commands) = setup_with_updates(cx, rx);
    click(w, "宏");
    click(w, "new-macro");
    click(w, "宏步骤输入框");
    w.simulate_input("Ctrl+C");
    w.simulate_keystrokes("enter");
    w.simulate_input("Ctrl+V");
    click(w, "配置文件");
    assert!(w.debug_bounds("auto-profile").is_none());
    assert!(w.debug_bounds("前台程序关联说明").is_some());
    click(w, "program-source-segment-2");
    click(w, "program-input");
    let path = format!(r"C:\Program Files\{}game.exe", r"Long Directory Name\".repeat(9));
    w.simulate_input(&path);
    w.simulate_keystrokes("enter");
    assert_eq!(apply_programs(&view, w, &mut commands, &tx), [path.as_str()]);
    click(w, "program-input");
    w.simulate_input("edit.exe");
    click(w, "add-manual");
    assert_eq!(
        apply_programs(&view, w, &mut commands, &tx),
        [path.as_str(), "edit.exe"]
    );
    let first = w.debug_bounds("program-row-0").unwrap();
    assert_eq!(first.size.height, w.debug_bounds("program-row-1").unwrap().size.height);
    click(w, "program-detail-0");
    assert!(w.debug_bounds("program-row-0").unwrap().size.height > first.size.height);
    click(w, "program-detail-0");
    assert_eq!(first, w.debug_bounds("program-row-0").unwrap());
    click(w, "宏");
    assert!(w.debug_bounds("宏步骤输入框").is_some());
    w.update(|_, cx| {
        let ui = view.read(cx);
        assert_eq!(ui.sequence.read(cx).value(), "Ctrl+C\nCtrl+V");
        assert_eq!(
            ui.state.library.profile(1).unwrap().programs,
            [path.as_str(), "edit.exe"]
        );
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
    click(w, "program-source-segment-2");
    click(w, "program-input");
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
        assert!(ui.programs.has_draft(cx));
        assert!(ui.state.library.profile(1).unwrap().programs.is_empty());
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
        ("宏步骤", "宏步骤说明"),
    ] {
        if heading == "宏步骤" {
            click(w, "宏");
            click(w, "new-macro");
        }
        let title = w.debug_bounds(heading).unwrap();
        let icon = w.debug_bounds(help).unwrap();
        assert_eq!(icon.left() - title.right(), px(4.), "{heading}");
        assert!((icon.center().y - title.center().y).abs() <= px(1.));
    }
}
