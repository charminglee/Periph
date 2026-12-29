use super::*;

#[gpui::test]
fn saves_split_dpi_to_the_active_stage_once(cx: &mut TestAppContext) {
    let (view, cx, mut commands) = setup(cx);
    click(cx, "性能");
    click(cx, "split-dpi");
    let (generation, stages) = cx.update(|_, cx| {
        let ui = view.read(cx);
        assert!(!ui.linked);
        assert!(!ui.temporary_dpi);
        (ui.state.generation, ui.state.values.stages.clone().unwrap())
    });
    click(cx, "X 轴 DPI-value");
    cx.simulate_input("1675");
    click(cx, "Y 轴 DPI-value");
    cx.simulate_input("1935");
    assert!(commands.try_recv().is_err());
    click(cx, "apply-dpi");
    let (sent_generation, command) = commands.try_recv().unwrap();
    assert_eq!(sent_generation, generation);
    let Command::EditStages { expected, edit } = command else {
        panic!("保存当前档应更新档位表")
    };
    assert_eq!(expected, stages);
    assert!(matches!(edit, StageEdit::Update(1, Dpi { x: 1675, y: 1935 })));
    cx.update(|window, cx| {
        view.update(cx, |ui, cx| {
            let mut state = ui.state.clone();
            let saved = expected.edited(edit, &mut state.preferences.disabled_stages).unwrap();
            state.values.dpi = Some(saved.values[saved.active]);
            state.values.stages = Some(saved);
            ui.pending = false;
            ui.sync(state, false, window, cx);
            cx.notify();
        });
        window.render_frame(cx);
        assert_eq!(window.find("apply-dpi").disabled(), Some(true));
        assert_eq!(window.find("cancel-dpi").disabled(), Some(true));
    });
    click(cx, "apply-dpi");
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn stage_save_requires_a_valid_change_and_cancel_restores_the_selected_slot(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    click(w, "性能");
    click(w, "stage-3");
    let check = |w: &mut VisualTestContext, save: bool, cancel: bool| {
        w.run_until_parked();
        w.update(|window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find("apply-dpi").disabled() == Some(true), !save);
            assert_eq!(window.find("cancel-dpi").disabled() == Some(true), !cancel);
        });
    };
    check(w, false, false);
    click(w, "apply-dpi");
    click(w, "DPI-value");
    w.simulate_input("99");
    check(w, false, true);
    w.simulate_keystrokes("ctrl-a");
    w.simulate_input("3300");
    w.simulate_keystrokes("enter");
    check(w, true, true);
    assert!(commands.try_recv().is_err());
    click(w, "DPI-value");
    w.simulate_keystrokes("ctrl-a");
    w.simulate_input("3200");
    check(w, false, false);
    w.simulate_keystrokes("enter");
    check(w, false, false);
    assert!(commands.try_recv().is_err());
    click(w, "split-dpi");
    check(w, false, true);
    click(w, "Y 轴 DPI-value");
    w.simulate_input("1550");
    check(w, true, true);
    click(w, "cancel-dpi");
    check(w, false, false);
    w.update(|_, cx| {
        let ui = view.read(cx);
        assert_eq!(ui.edit_stage, Some(3));
        assert!(ui.linked);
        assert_eq!(ui.read(Field::X, cx), Ok(3200));
        assert_eq!(ui.read(Field::Y, cx), Ok(3200));
        assert_eq!(ui.read(Field::TempX, cx), Ok(800));
    });
    let slider = w.debug_bounds("DPI").unwrap();
    let mut point = slider.center();
    point.y = slider.bottom() - px(6.);
    w.simulate_click(point, Default::default());
    check(w, true, true);
    click(w, "cancel-dpi");
    check(w, false, false);
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn temporary_dpi_preserves_saved_values_and_restores_the_selected_stage(cx: &mut TestAppContext) {
    let (view, cx, mut commands) = setup(cx);
    click(cx, "性能");
    click(cx, "temporary-dpi");
    click(cx, "临时 DPI-value");
    cx.simulate_input("1250");
    cx.update(|_, cx| {
        let ui = view.read(cx);
        assert!(ui.temporary_dpi && ui.linked);
        assert_eq!(ui.read(Field::X, cx), Ok(800));
        assert_eq!(ui.read(Field::TempX, cx), Ok(1250));
    });
    assert!(commands.try_recv().is_err());
    click(cx, "apply-temporary");
    let (_, Command::Apply(Setting::Dpi(dpi))) = commands.try_recv().unwrap() else {
        panic!("临时调整只能写入当前 DPI")
    };
    assert_eq!(dpi, Dpi { x: 1250, y: 1250 });
    cx.update(|window, cx| {
        view.update(cx, |ui, cx| {
            let mut snapshot = ui.state.clone();
            snapshot.values.dpi = Some(dpi);
            ui.pending = false;
            ui.sync(snapshot, true, window, cx);
            assert!(ui.temporary_dpi);
            assert_eq!(ui.read(Field::TempX, cx), Ok(1250));
            assert_eq!(ui.read(Field::X, cx), Ok(800));
            cx.notify();
        });
    });
    assert!(commands.try_recv().is_err());
    click(cx, "temporary-dpi");
    assert!(matches!(
        commands.try_recv(),
        Ok((
            _,
            Command::EditStages {
                edit: StageEdit::Select(1),
                ..
            }
        ))
    ));
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn a_paused_stage_keeps_its_original_slot_and_restores_by_pause_index(cx: &mut TestAppContext) {
    let (view, cx, mut commands) = setup(cx);
    cx.update(|window, cx| {
        view.update(cx, |ui, cx| {
            let mut snapshot = ui.state.clone();
            let stages = snapshot
                .values
                .stages
                .as_ref()
                .unwrap()
                .edited(StageEdit::Disable, &mut snapshot.preferences.disabled_stages)
                .unwrap();
            snapshot.values.dpi = Some(stages.values[stages.active]);
            snapshot.values.stages = Some(stages);
            ui.sync(snapshot, false, window, cx);
            assert_eq!(ui.read(Field::X, cx), Ok(1600));
            assert!(!ui.temporary_dpi);
            cx.notify();
        });
    });
    click(cx, "性能");
    click(cx, "stage-1");
    assert!(commands.try_recv().is_err());
    cx.update(|_, cx| {
        let ui = view.read(cx);
        assert_eq!(ui.read(Field::X, cx), Ok(800));
        assert!(!ui.temporary_dpi);
    });
    click(cx, "apply-dpi");
    assert!(commands.try_recv().is_err());
    click(cx, "stage-enabled");
    assert!(matches!(
        commands.try_recv(),
        Ok((
            _,
            Command::EditStages {
                edit: StageEdit::Enable(0),
                ..
            }
        ))
    ));
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn selecting_a_stage_only_changes_the_editor_and_saves_to_that_stage(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    w.simulate_resize(size(px(870.), px(610.)));
    click(w, "性能");
    assert!(w.debug_bounds("stage-enabled").unwrap().bottom() < w.debug_bounds("split-dpi").unwrap().top());
    assert!(w.debug_bounds("more").is_none());
    assert!(w.debug_bounds("less").is_none());
    click(w, "stage-3");
    w.update(|_, cx| {
        let ui = view.read(cx);
        assert_eq!(ui.read(Field::X, cx), Ok(3200));
        assert_eq!(ui.read(Field::TempX, cx), Ok(800));
        assert!(!ui.temporary_dpi);
    });
    click(w, "DPI-value");
    w.simulate_input("3350");
    assert!(commands.try_recv().is_err());
    click(w, "apply-dpi");
    let (_, Command::EditStages { expected, edit }) = commands.try_recv().unwrap() else {
        panic!("保存应更新选中的档位")
    };
    assert_eq!(expected.active, 1);
    assert!(matches!(edit, StageEdit::Update(3, Dpi { x: 3350, y: 3350 })));
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn toggling_an_inactive_stage_keeps_the_selected_slot_and_current_dpi(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    click(w, "性能");
    click(w, "stage-0");
    assert!(commands.try_recv().is_err());
    click(w, "stage-enabled");
    let (_, Command::EditStages { expected, edit }) = commands.try_recv().unwrap() else {
        panic!("应停用第一个档位")
    };
    assert!(matches!(edit, StageEdit::DisableAt(0)));
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            let mut snapshot = ui.state.clone();
            let stages = expected
                .edited(edit, &mut snapshot.preferences.disabled_stages)
                .unwrap();
            assert_eq!(snapshot.values.dpi, Some(stages.values[stages.active]));
            snapshot.values.stages = Some(stages);
            ui.pending = false;
            ui.sync(snapshot, false, window, cx);
            assert_eq!(ui.read(Field::X, cx), Ok(400));
            assert!(!ui.temporary_dpi);
            cx.notify();
        });
    });
    click(w, "设备概览");
    click(w, "stage-0");
    assert!(commands.try_recv().is_err());
    w.update(|_, cx| assert_eq!(view.read(cx).page, 1));
    click(w, "stage-enabled");
    assert!(matches!(
        commands.try_recv(),
        Ok((
            _,
            Command::EditStages {
                edit: StageEdit::Enable(0),
                ..
            }
        ))
    ));
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn disabling_the_current_stage_preserves_the_last_enabled_stage(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    click(w, "性能");
    click(w, "stage-enabled");
    let (
        _,
        Command::EditStages {
            edit: StageEdit::Disable,
            ..
        },
    ) = commands.try_recv().unwrap()
    else {
        panic!("应停用正在使用的档位")
    };
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            let mut snapshot = ui.state.clone();
            let mut table = snapshot.values.stages.take().unwrap();
            while table.values.len() > 1 {
                table = table
                    .edited(StageEdit::Disable, &mut snapshot.preferences.disabled_stages)
                    .unwrap();
            }
            snapshot.values.dpi = Some(table.values[0]);
            snapshot.values.stages = Some(table);
            ui.pending = false;
            ui.sync(snapshot, false, window, cx);
            cx.notify();
        });
    });
    click(w, "stage-0");
    click(w, "stage-enabled");
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn power_readouts_accept_exact_values_and_reject_invalid_steps(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    click(w, "电源");
    click(w, "硬件低能耗阈值-value");
    w.simulate_input("23");
    w.simulate_keystrokes("enter");
    w.run_until_parked();
    assert!(commands.try_recv().is_err());
    w.update(|_, cx| assert!(view.read(cx).read(Field::Low, cx).is_err()));
    w.simulate_keystrokes("ctrl-a");
    w.simulate_input("25");
    w.simulate_keystrokes("enter");
    w.run_until_parked();
    assert!(matches!(
        commands.try_recv(),
        Ok((3, Command::Apply(Setting::LowPower(25))))
    ));
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn overview_shortcuts_keep_the_card_open_and_support_arrow_keys(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    w.simulate_resize(size(px(1040.), px(732.)));
    w.run_until_parked();
    let first = w.debug_bounds("go-dpi").unwrap();
    let last = w.debug_bounds("go-profiles").unwrap();
    assert_eq!(first.origin.x, px(262.));
    assert_eq!(last.size.width, first.size.width);
    assert!(last.bottom() <= px(732.));
    assert_eq!(w.debug_bounds("stage-0").unwrap().size.height, px(30.));
    click(w, "polling-segment-2");
    w.update(|_, cx| assert_eq!(view.read(cx).page, 0));
    assert!(commands.try_recv().is_err());
    w.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("polling-segment-2").focused(), Some(true));
        window.press("left", cx);
        assert_eq!(window.find("polling-segment-1").focused(), Some(true));
        window.press("enter", cx);
    });
    w.run_until_parked();
    assert!(matches!(
        commands.try_recv(),
        Ok((3, Command::Apply(Setting::Polling(500))))
    ));
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn wheel_levels_fit_the_minimum_window_and_change_only_the_selected_setting(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    w.simulate_resize(size(px(870.), px(610.)));
    click(w, "滚轮");
    let left = w.debug_bounds("scroll-level-1-segment-4").unwrap();
    let right = w.debug_bounds("scroll-level-0-segment-4").unwrap();
    assert_eq!(left.size.height, px(32.));
    assert_eq!(left.origin.y, right.origin.y);
    assert!(left.right() < right.left() && right.right() < px(870.));
    click(w, "scroll-level-1-segment-4");
    w.update(|_, cx| {
        let ui = view.read(cx);
        assert!(ui.pending);
        assert_eq!(ui.message.as_deref(), Ok(""));
    });
    assert!(matches!(
        commands.try_recv(),
        Ok((3, Command::Apply(Setting::SmartLevel(5))))
    ));
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn clicking_the_slider_discards_the_uncommitted_text(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    click(w, "电源");
    click(w, "低电量提醒-value");
    w.simulate_input("32");
    let row = w.debug_bounds("低电量提醒").unwrap();
    let mut position = row.center();
    position.y = row.bottom() - px(6.);
    w.simulate_click(position, Default::default());
    w.run_until_parked();
    w.update(|_, cx| assert_eq!(view.read(cx).read(Field::Alert, cx), Ok(50)));
    assert!(matches!(commands.try_recv(), Ok((_, Command::Preferences(prefs))) if prefs.low_alert == 50));
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn power_card_spans_both_settings_columns_at_minimum_width(cx: &mut TestAppContext) {
    let (_, w, mut commands) = setup(cx);
    w.simulate_resize(size(px(870.), px(610.)));
    click(w, "go-power");
    let battery = w.debug_bounds("battery").unwrap();
    let sleep = w.debug_bounds("无线休眠").unwrap();
    let idle = w.debug_bounds("闲置熄灯").unwrap();
    assert!(battery.top() > w.debug_bounds("titlebar-drag").unwrap().bottom());
    assert!(battery.bottom() < sleep.top());
    assert_eq!(sleep.top(), idle.top());
    assert_eq!(battery.left(), sleep.left());
    assert_eq!(battery.right(), idle.right());
    assert!(w.debug_bounds("充满提醒").unwrap().bottom() < px(610.));
    assert!(commands.try_recv().is_err());
}
