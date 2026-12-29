use super::*;

#[gpui::test]
fn saves_split_dpi_to_the_active_stage_once(cx: &mut TestAppContext) {
    let (view, cx, mut commands) = setup(cx);
    click(cx, "性能");
    click(cx, "split-dpi");
    let (generation, stages) = cx.update(|window, cx| {
        view.update(cx, |ui, cx| {
            assert!(!ui.linked);
            assert!(!ui.temporary_dpi);
            ui.set_number(Field::X, 1675, window, cx);
            ui.set_number(Field::Y, 1935, window, cx);
            (ui.state.generation, ui.state.values.stages.clone().unwrap())
        })
    });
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
