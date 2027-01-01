use std::sync::Arc;

use device_core::Command;
use device_core::profiles::{Edit, MAX_PROGRAMS, Profile, versioned_program};
use nyui::gpui::test::TestQueryExt as _;
use nyui::gpui::{self, TestAppContext, px, size};

use super::{Candidate, RunningProgram};
use crate::desktop::tests::{apply_programs, click, setup_with_updates};
use crate::{RequestKind, Update};

#[gpui::test]
fn association_sources_reflow_and_long_rules_stay_inside_the_card(cx: &mut TestAppContext) {
    let (view, w, _) = setup_with_updates(cx, async_channel::unbounded().1);
    click(w, "配置文件");
    w.update(|_, cx| {
        view.update(cx, |ui, cx| {
            Arc::make_mut(&mut ui.state.library).profiles[0].programs =
                vec![format!(r"D:\{}\{}.exe", "重复路径".repeat(36), "x".repeat(70))];
            cx.notify();
        });
    });
    for width in [1040., 980., 870.] {
        w.simulate_resize(size(px(width), px(1200.)));
        w.run_until_parked();
        let list = w.debug_bounds("program-rules").unwrap();
        let row = w.debug_bounds("program-row-0").unwrap();
        let tabs = w.debug_bounds("program-source").unwrap();
        let delete = w.debug_bounds("remove-program-0").unwrap();
        assert!(
            row.size.height >= px(50.) && row.size.height <= px(60.),
            "{width} {row:?}"
        );
        assert!(delete.right() <= row.right() && row.right() <= list.right());
        assert!(tabs.right() <= px(width) - px(38.));
        assert!(tabs.size.width >= px(280.));
        if width >= 980. {
            assert_eq!(row.top(), tabs.top());
            assert!(list.right() < tabs.left());
        } else {
            assert!(
                list.bottom() < tabs.top() && list.bottom() >= row.bottom(),
                "{list:?} {row:?} {tabs:?}"
            );
            assert_eq!(list.left(), tabs.left());
        }
        click(w, "program-detail-0");
        let expanded = w.debug_bounds("program-row-0").unwrap();
        assert!(expanded.size.height > row.size.height, "{expanded:?}");
        assert_eq!(expanded.size.width, row.size.width);
        click(w, "program-detail-0");
        assert!(w.debug_bounds("save-programs").is_none());
        assert!(w.debug_bounds("revert-programs").is_none());
        let panel = w.debug_bounds("program-panel").unwrap();
        let running = w.debug_bounds("running-programs").unwrap();
        assert_eq!(running.size.height, px(248.));
        assert_eq!(panel.bottom(), running.bottom());
        click(w, "program-source-segment-1");
        assert!(w.debug_bounds("browse-programs").is_some());
        assert_eq!(w.debug_bounds("program-panel").unwrap(), panel);
        click(w, "program-source-segment-2");
        assert!(w.debug_bounds("program-input").is_some());
        assert_eq!(w.debug_bounds("program-panel").unwrap(), panel);
        click(w, "program-source-segment-0");
        assert_eq!(w.debug_bounds("running-programs").unwrap(), running);
    }
    click(w, "program-source-segment-2");
    w.simulate_resize(size(px(870.), px(610.)));
    w.run_until_parked();
    let position = w.debug_bounds("前台程序关联").unwrap().center();
    w.simulate_mouse_move(position, None, Default::default());
    w.simulate_event(gpui::ScrollEvent {
        position,
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-600.))),
        modifiers: Default::default(),
        touch_phase: gpui::TouchPhase::Moved,
        source: gpui::ScrollSource::Pointer,
    });
    w.run_until_parked();
    assert!(w.debug_bounds("add-manual").unwrap().bottom() <= px(610.));
    assert!(w.debug_bounds("program-source").unwrap().top() > px(76.));
}

#[gpui::test]
fn manual_rules_autosave_only_after_valid_add_edit_and_delete(cx: &mut TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let (view, w, mut commands) = setup_with_updates(cx, rx);
    click(w, "配置文件");
    click(w, "program-source-segment-2");
    click(w, "program-input");
    w.simulate_input(r#""D:/Apps/Tool.exe""#);
    assert!(commands.try_recv().is_err());
    w.simulate_keystrokes("enter");
    assert_eq!(apply_programs(&view, w, &mut commands, &tx), [r"D:\Apps\Tool.exe"]);
    click(w, "program-input");
    w.simulate_input(r"d:\apps\tool.exe");
    w.simulate_keystrokes("enter");
    w.run_until_parked();
    assert!(w.debug_bounds("program-manual-error").is_some());
    click(w, "program-mode-segment-1");
    click(w, "program-input");
    w.simulate_keystrokes("ctrl-a");
    w.simulate_input("[");
    click(w, "add-manual");
    assert!(w.debug_bounds("program-manual-error").is_some());
    click(w, "program-input");
    w.simulate_keystrokes("ctrl-a");
    w.simulate_input(r"\\Games\\v\d+\\game\.exe$");
    click(w, "add-manual");
    assert!(w.debug_bounds("program-manual-error").is_none());
    let regex = r"re:\\Games\\v\d+\\game\.exe$";
    assert_eq!(
        apply_programs(&view, w, &mut commands, &tx),
        [r"D:\Apps\Tool.exe", regex]
    );
    click(w, "edit-program-0");
    w.simulate_input("bad");
    w.simulate_keystrokes("enter");
    w.run_until_parked();
    assert!(w.debug_bounds("program-edit-error").is_some());
    w.simulate_keystrokes("escape");
    w.run_until_parked();
    assert!(w.debug_bounds("program-editor").is_none());
    w.update(|_, cx| assert_eq!(view.read(cx).program_rules()[0], r"D:\Apps\Tool.exe"));
    click(w, "edit-program-0");
    click(w, "confirm-program");
    assert!(commands.try_recv().is_err());
    click(w, "edit-program-0");
    w.simulate_input("tool.exe");
    w.simulate_keystrokes("enter");
    assert_eq!(apply_programs(&view, w, &mut commands, &tx), ["tool.exe", regex]);
    click(w, "remove-program-1");
    assert_eq!(apply_programs(&view, w, &mut commands, &tx), ["tool.exe"]);
    click(w, "remove-program-0");
    assert!(apply_programs(&view, w, &mut commands, &tx).is_empty());
    assert!(w.debug_bounds("program-row-0").is_none());
}

#[gpui::test]
fn failed_program_writes_preserve_input_and_closing_waits_for_the_retry(cx: &mut TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let (view, w, mut commands) = setup_with_updates(cx, rx);
    click(w, "配置文件");
    click(w, "program-source-segment-2");
    click(w, "program-input");
    w.simulate_input("demo.exe");
    click(w, "add-manual");
    assert!(matches!(
        commands.try_recv(),
        Ok((
            _,
            Command::Edit {
                edit: Edit::Programs { id: 1, .. },
                ..
            }
        ))
    ));
    let state = w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            assert!(!ui.request_close(window, cx));
            ui.state.clone()
        })
    });
    tx.try_send(Update::Result(state, Err("写入失败".into()), RequestKind::Other))
        .unwrap();
    w.run_until_parked();
    assert!(w.debug_bounds("program-row-0").is_none());
    w.update(|_, cx| assert_eq!(view.read(cx).programs.manual.read(cx).value().as_ref(), "demo.exe"));
    click(w, "add-manual");
    w.update(|window, cx| assert!(!view.update(cx, |ui, cx| ui.request_close(window, cx))));
    assert_eq!(apply_programs(&view, w, &mut commands, &tx), ["demo.exe"]);
    assert!(w.windows().is_empty());
}

#[gpui::test]
fn running_programs_and_version_rules_update_matches_after_autosave(cx: &mut TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let (view, w, mut commands) = setup_with_updates(cx, rx);
    let versioned = r"C:\Program Files\WindowsApps\Demo.App_1.0.0.0_x64__publisher\app\demo.exe";
    let other = r"D:\Games\game.exe";
    click(w, "配置文件");
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            let mut state = ui.state.clone();
            let lib = Arc::make_mut(&mut state.library);
            lib.revision += 1;
            lib.profiles.push(Profile {
                id:       2,
                name:     "游戏".into(),
                programs: vec!["game.exe".into()],
                preset:   lib.profiles[0].preset.clone(),
            });
            ui.sync(state, false, window, cx);
            ui.programs.running = [versioned, other]
                .map(|path| Candidate {
                    owner:        None,
                    version_rule: versioned_program(path),
                    program:      RunningProgram {
                        path:   path.into(),
                        titles: if path == versioned {
                            vec!["演示".into(), "第二窗口".into()]
                        } else {
                            vec!["游戏窗口".into()]
                        },
                    },
                })
                .into();
            ui.load_profile(Some(1), window, cx);
            assert!(
                ui.validate_program(ui.program_rules(), "GAME.EXE", None)
                    .unwrap_err()
                    .contains("游戏")
            );
        });
    });
    w.run_until_parked();
    assert!(w.debug_bounds("associated-elsewhere-1").is_some());
    assert!(w.debug_bounds("add-running-1").is_none());
    click(w, "program-search");
    w.simulate_input("第二");
    w.run_until_parked();
    assert!(w.debug_bounds("associated-elsewhere-1").is_none());
    click(w, "add-version-0");
    assert_eq!(
        apply_programs(&view, w, &mut commands, &tx),
        [versioned_program(versioned).unwrap()]
    );
    assert!(w.debug_bounds("associated-0").is_some());
    click(w, "program-search");
    w.simulate_keystrokes("ctrl-a backspace");
    click(w, "remove-program-0");
    assert!(apply_programs(&view, w, &mut commands, &tx).is_empty());
    click(w, "add-running-0");
    assert_eq!(apply_programs(&view, w, &mut commands, &tx), [versioned]);
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            assert_eq!(ui.program_rules(), [versioned]);
            ui.add_programs(vec![other.into(), r"E:\Apps\Game.exe".into()], window, cx);
            let mut state = ui.state.clone();
            state.current_profile = Some(2);
            ui.sync(state, false, window, cx);
            assert_eq!(ui.profile_id, Some(1));
            assert_eq!(ui.program_rules(), [versioned]);
        });
    });
    assert_eq!(apply_programs(&view, w, &mut commands, &tx).len(), 3);
    assert!(w.debug_bounds("associated-1").is_some());
    let label = w.update(|window, _| window.find_by_label("游戏").bounds());
    w.simulate_click(label.center(), Default::default());
    w.run_until_parked();
    w.update(|window, cx| assert!(!nyui::has_dialog(window, cx)));
    w.update(|_, cx| {
        let ui = view.read(cx);
        assert_eq!(ui.profile_id, Some(2));
        assert_eq!(ui.program_rules(), ["game.exe"]);
    });
    click(w, "program-source-segment-2");
    click(w, "program-input");
    w.simulate_input("draft.exe");
    w.update(|window, cx| {
        view.update(cx, |ui, cx| ui.select_profile(1, window, cx));
        assert!(nyui::has_dialog(window, cx));
        assert_eq!(view.read(cx).profile_id, Some(2));
    });
    click(w, "discard-programs-confirm");
    w.update(|_, cx| {
        assert_eq!(view.read(cx).profile_id, Some(1));
        assert!(!view.read(cx).programs.has_draft(cx));
    });
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn multiple_files_skip_duplicates_and_allow_edits_at_capacity(cx: &mut TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let (view, w, mut commands) = setup_with_updates(cx, rx);
    click(w, "配置文件");
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            let mut paths = vec![r"D:\Games\1.exe".into(), "wrong.txt".into()];
            paths.extend((0..=MAX_PROGRAMS).map(|i| format!(r"D:\Games\{i}.exe")));
            ui.add_programs(paths, window, cx);
        })
    });
    assert_eq!(apply_programs(&view, w, &mut commands, &tx).len(), MAX_PROGRAMS);
    w.update(|_, cx| {
        let ui = view.read(cx);
        let rules = ui.program_rules();
        assert_eq!(rules.len(), MAX_PROGRAMS);
        assert!(
            ui.validate_program(rules, "extra.exe", None)
                .unwrap_err()
                .contains("32")
        );
        assert!(ui.validate_program(rules, "extra.exe", Some(0)).is_ok());
        assert!(ui.validate_program(rules, r"D:\Games\1.exe", Some(0)).is_ok());
        assert!(ui.validate_program(rules, r"d:/games/1.exe", Some(1)).is_err());
    });
    w.run_until_parked();
    let list = w.debug_bounds("program-list").unwrap();
    let last = w.debug_bounds("program-row-31").unwrap();
    assert_eq!(list.size.height, px(328.));
    assert!(
        last.bottom() <= list.bottom() && last.top() >= list.top(),
        "{last:?}, {list:?}"
    );
    assert!(commands.try_recv().is_err());
}
