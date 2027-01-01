use std::sync::Arc;

use device_core::Command;
use device_core::profiles::{Edit, MAX_PROGRAMS, Profile, versioned_program};
use nyui::gpui::test::TestQueryExt as _;
use nyui::gpui::{self, TestAppContext, px, size};

use super::{Candidate, RunningProgram};
use crate::desktop::tests::{click, setup_with_updates};

#[gpui::test]
fn association_sources_reflow_and_long_rules_stay_inside_the_card(cx: &mut TestAppContext) {
    let (view, w, _) = setup_with_updates(cx, async_channel::unbounded().1);
    click(w, "配置文件");
    w.update(|_, cx| {
        view.update(cx, |ui, cx| {
            ui.programs.rules = vec![format!(r"D:\{}\{}.exe", "重复路径".repeat(36), "x".repeat(70))];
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
        assert!(w.debug_bounds("save-programs").unwrap().top() > w.debug_bounds("running-programs").unwrap().bottom());
    }
    click(w, "program-source-segment-1");
    assert!(w.debug_bounds("browse-programs").is_some());
    click(w, "program-source-segment-2");
    assert!(w.debug_bounds("program-input").is_some());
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
    assert!(w.debug_bounds("save-programs").unwrap().bottom() <= px(610.));
    assert!(w.debug_bounds("program-source").unwrap().top() > px(76.));
}

#[gpui::test]
fn manual_rules_validate_before_editing_cancel_and_save(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup_with_updates(cx, async_channel::unbounded().1);
    click(w, "配置文件");
    click(w, "save-programs");
    assert!(commands.try_recv().is_err());
    click(w, "program-source-segment-2");
    click(w, "program-input");
    w.simulate_input(r#""D:/Apps/Tool.exe""#);
    w.simulate_keystrokes("enter");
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
    click(w, "edit-program-0");
    w.simulate_input("bad");
    w.simulate_keystrokes("enter");
    w.run_until_parked();
    assert!(w.debug_bounds("program-edit-error").is_some());
    w.simulate_keystrokes("escape");
    w.run_until_parked();
    assert!(w.debug_bounds("program-editor").is_none());
    w.update(|_, cx| assert_eq!(view.read(cx).programs.rules[0], r"D:\Apps\Tool.exe"));
    click(w, "edit-program-0");
    w.simulate_input("tool.exe");
    w.simulate_keystrokes("enter");
    click(w, "save-programs");
    let (_, Command::Edit { revision, edit }) = commands.try_recv().unwrap() else {
        panic!()
    };
    assert_eq!(revision, 5);
    assert!(matches!(&edit, Edit::Programs { id: 1, programs }
        if programs == &["tool.exe", r"re:\\Games\\v\d+\\game\.exe$"]));
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            let mut state = ui.state.clone();
            state.library = Arc::new(state.library.edited(edit, None).unwrap());
            ui.pending = false;
            ui.sync(state, false, window, cx);
            cx.notify();
        })
    });
    click(w, "save-programs");
    assert!(commands.try_recv().is_err());
    click(w, "remove-program-0");
    click(w, "revert-programs");
    assert!(w.debug_bounds("program-row-1").is_some());
    click(w, "remove-program-1");
    click(w, "remove-program-0");
    click(w, "save-programs");
    assert!(matches!(commands.try_recv(), Ok((_, Command::Edit {
        revision: 6, edit: Edit::Programs { id: 1, programs }
    })) if programs.is_empty()));
}

#[gpui::test]
fn running_windows_use_all_titles_and_preview_the_same_matching_order_as_the_agent(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup_with_updates(cx, async_channel::unbounded().1);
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
            assert!(ui.validate_program("GAME.EXE", None).unwrap_err().contains("游戏"));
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
    assert!(w.debug_bounds("associated-0").is_some());
    click(w, "program-search");
    w.simulate_keystrokes("ctrl-a backspace");
    click(w, "remove-program-0");
    click(w, "add-running-0");
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            assert_eq!(ui.programs.rules, [versioned]);
            ui.add_programs(vec![other.into(), r"E:\Apps\Game.exe".into()], window, cx);
            let mut state = ui.state.clone();
            state.current_profile = Some(2);
            ui.sync(state, false, window, cx);
            assert_eq!(ui.profile_id, Some(1));
            assert_eq!(ui.programs.rules.len(), 3);
        });
    });
    w.run_until_parked();
    assert!(w.debug_bounds("associated-1").is_some());
    let label = w.update(|window, _| window.find_by_label("游戏").bounds());
    w.simulate_click(label.center(), Default::default());
    w.run_until_parked();
    w.update(|window, cx| assert!(nyui::has_dialog(window, cx)));
    click(w, "discard-programs-confirm");
    w.update(|_, cx| {
        let ui = view.read(cx);
        assert_eq!(ui.profile_id, Some(2));
        assert_eq!(ui.programs.rules, ["game.exe"]);
    });
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn multiple_files_skip_duplicates_and_allow_edits_at_capacity(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup_with_updates(cx, async_channel::unbounded().1);
    click(w, "配置文件");
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            let mut paths = vec![r"D:\Games\1.exe".into(), "wrong.txt".into()];
            paths.extend((0..=MAX_PROGRAMS).map(|i| format!(r"D:\Games\{i}.exe")));
            ui.add_programs(paths, window, cx);
            assert_eq!(ui.programs.rules.len(), MAX_PROGRAMS);
            assert!(ui.validate_program("extra.exe", None).unwrap_err().contains("32"));
            assert!(ui.validate_program("extra.exe", Some(0)).is_ok());
            assert!(ui.validate_program(r"D:\Games\1.exe", Some(0)).is_ok());
            assert!(ui.validate_program(r"d:/games/1.exe", Some(1)).is_err());
        })
    });
    w.run_until_parked();
    let list = w.debug_bounds("program-list").unwrap();
    let last = w.debug_bounds("program-row-31").unwrap();
    assert_eq!(list.size.height, px(328.));
    assert!(
        last.bottom() <= list.bottom() && last.top() >= list.top(),
        "{last:?}, {list:?}"
    );
    click(w, "revert-programs");
    w.update(|_, cx| assert!(view.read(cx).programs.rules.is_empty()));
    assert!(commands.try_recv().is_err());
}
