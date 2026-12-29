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
    click(cx, "apply-dpi");
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn temporary_dpi_preserves_saved_values_and_restores_the_selected_stage(cx: &mut TestAppContext) {
    let (view, cx, mut commands) = setup(cx);
    click(cx, "性能");
    click(cx, "temporary-dpi");
    cx.update(|window, cx| {
        view.update(cx, |ui, cx| {
            assert!(ui.temporary_dpi && ui.linked);
            ui.set_number(Field::TempX, 1250, window, cx);
            assert_eq!(ui.read(Field::X, cx), Ok(800));
        });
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
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click(("stage", 1usize), cx);
    });
    cx.run_until_parked();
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
    let (_, w, mut commands) = setup(cx);
    w.simulate_resize(size(px(870.), px(610.)));
    click(w, "滚轮");
    let left = w.debug_bounds("scroll-level-1-segment-4").unwrap();
    let right = w.debug_bounds("scroll-level-0-segment-4").unwrap();
    assert_eq!(left.size.height, px(32.));
    assert_eq!(left.origin.y, right.origin.y);
    assert!(left.right() < right.left() && right.right() < px(870.));
    click(w, "scroll-level-1-segment-4");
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
