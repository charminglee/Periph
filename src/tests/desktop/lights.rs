use device_core::buttons::{Action, Button as Key};
use device_core::profiles::Edit;

use super::*;

#[gpui::test]
fn button_map_keeps_left_click_locked_and_assigns_the_selected_key(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    click(w, "按键映射");
    click(w, "key-7");
    click(w, "key-0");
    w.update(|_, cx| assert_eq!(view.read(cx).edit_button, Key::Right));
    click(w, "assign-配置文件-segment-0");
    assert!(commands.try_recv().is_err());
    click(w, "assign-DPI 与滚轮-segment-0");
    let (
        _,
        Command::Edit {
            edit:
                Edit::Assign {
                    button,
                    expected,
                    action,
                    slot,
                    profile,
                },
            ..
        },
    ) = commands.try_recv().unwrap()
    else {
        panic!("未收到按键映射命令");
    };
    assert_eq!(button, Key::Right);
    assert_eq!(expected, Key::Right.standard());
    assert_eq!(action, Action::CycleDpi);
    w.update(|_, cx| {
        let state = &view.read(cx).state;
        assert_eq!(Some(slot), state.board.active);
        assert_eq!(profile, state.current_profile);
    });
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn lighting_off_restores_saved_brightness_when_selecting_an_effect(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    click(w, "灯光");
    let off = w.debug_bounds("lamp-off").unwrap();
    let first = w.debug_bounds("lamp-effect-segment-0").unwrap();
    assert!(off.right() < first.left());
    assert_eq!(off.top(), first.top());
    click(w, "lamp-off");
    assert!(matches!(
        commands.try_recv(),
        Ok((_, Command::Apply(Setting::Brightness(0))))
    ));
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            let mut state = ui.state.clone();
            state.preferences.last_brightness = 80;
            state.values.brightness = Some(0);
            ui.pending = false;
            ui.sync(state, false, window, cx);
            cx.notify();
        });
    });
    w.run_until_parked();
    assert!(w.debug_bounds("apply-lights").is_none());
    click(w, "lamp-off");
    assert!(commands.try_recv().is_err());
    click(w, "lamp-effect-segment-4");
    assert!(matches!(
        commands.try_recv(),
        Ok((_, Command::Apply(Setting::Brightness(80))))
    ));
    assert!(commands.try_recv().is_err());
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            let mut state = ui.state.clone();
            state.values.brightness = Some(80);
            ui.pending = false;
            ui.sync(state, false, window, cx);
        });
    });
    let (_, Command::Lights(lights)) = commands.try_recv().unwrap() else {
        panic!("恢复亮度后应应用所选灯效");
    };
    assert!(lights.zones.iter().all(|lamp| lamp.effect == Effect::Wave));
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn lighting_applies_reverse_wave_to_the_whole_device(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    w.simulate_resize(size(px(870.), px(610.)));
    click(w, "灯光");
    for selector in ["zone-0", "multi", "all", "preview", "分区亮度"] {
        assert!(w.debug_bounds(selector).is_none());
    }
    assert_eq!(
        w.debug_bounds("lamp-off").unwrap().top(),
        w.debug_bounds("lamp-effect-segment-8").unwrap().top()
    );
    click(w, "lamp-effect-segment-4");
    assert!(w.debug_bounds("apply-lights").is_none());
    assert!(w.debug_bounds("速度").unwrap().bottom() < w.debug_bounds("reverse").unwrap().top());
    let (_, Command::Lights(wave)) = commands.try_recv().unwrap() else {
        panic!("选择波浪后应立即应用");
    };
    assert_eq!(wave.zones[0].effect, Effect::Wave);
    assert!(!wave.zones[0].reverse);
    let speed = w.debug_bounds("速度").unwrap();
    let mut position = speed.center();
    position.x = speed.right() - px(10.);
    position.y = speed.bottom() - px(6.);
    w.simulate_click(position, Default::default());
    click(w, "reverse");
    assert!(commands.try_recv().is_err());
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            let mut state = ui.state.clone();
            state.lighting = Some(*wave);
            ui.pending = false;
            ui.sync(state, false, window, cx);
        });
    });
    let (_, Command::Lights(lights)) = commands.try_recv().unwrap() else {
        panic!("未收到灯光应用命令");
    };
    assert!(
        lights
            .zones
            .iter()
            .all(|lamp| lamp.effect == Effect::Wave && lamp.reverse && lamp.speed == 5)
    );
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn existing_mixed_lighting_changes_only_after_a_user_edit(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            let mut state = ui.state.clone();
            let zones = &mut state.lighting.as_mut().unwrap().zones;
            zones[0].brightness = 80;
            zones[1].brightness = 30;
            zones[1].effect = Effect::Fire;
            ui.sync(state, false, window, cx);
        });
    });
    click(w, "灯光");
    assert!(commands.try_recv().is_err());
    w.update(|_, cx| {
        let lights = view.read(cx).state.lighting.as_ref().unwrap();
        assert_eq!(lights.zones[1].effect, Effect::Fire);
        assert_eq!(lights.zones[1].brightness, 30);
    });
    click(w, "swatch-1");
    let (_, Command::Lights(lights)) = commands.try_recv().unwrap() else {
        panic!("未收到灯光应用命令");
    };
    let expected = Zone {
        color: 0x44D62C,
        ..Default::default()
    };
    assert!(lights.zones.iter().all(|lamp| *lamp == expected));
    assert!(lights.native());
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn invalid_light_color_blocks_apply_but_not_global_brightness(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    click(w, "灯光");
    w.update(|window, cx| {
        let color = view.read(cx).first_color.clone();
        color.update(cx, |input, cx| input.replace_all("#123", window, cx));
    });
    w.run_until_parked();
    assert!(commands.try_recv().is_err());
    click(w, "亮度-value");
    w.simulate_input("40");
    w.simulate_keystrokes("enter");
    w.run_until_parked();
    assert!(matches!(
        commands.try_recv(),
        Ok((_, Command::Apply(Setting::Brightness(40))))
    ));
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn lighting_keeps_the_latest_valid_color_while_a_write_is_pending(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    click(w, "灯光");
    click(w, "swatch-1");
    let (_, Command::Lights(first)) = commands.try_recv().unwrap() else {
        panic!("点选色板后应立即应用");
    };
    for text in ["#123456", "#AB", "#ABCDEF"] {
        w.update(|window, cx| {
            let input = view.read(cx).first_color.clone();
            input.update(cx, |input, cx| input.replace_all(text, window, cx));
        });
        w.run_until_parked();
    }
    assert!(commands.try_recv().is_err());
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            let mut state = ui.state.clone();
            state.lighting = Some(*first);
            ui.pending = false;
            ui.sync(state, false, window, cx);
        });
    });
    let (_, Command::Lights(last)) = commands.try_recv().unwrap() else {
        panic!("应自动应用最后一次输入的颜色");
    };
    assert!(last.zones.iter().all(|lamp| lamp.color == 0xABCDEF));
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn lighting_waits_for_wake_and_drops_edits_on_reconnect(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    click(w, "灯光");
    for (hidden, reconnect) in [(true, false), (false, true), (true, false), (false, false)] {
        w.update(|window, cx| {
            view.update(cx, |ui, cx| {
                let mut state = ui.state.clone();
                state.lights_hidden = hidden;
                if reconnect {
                    state.generation += 1;
                }
                ui.sync(state, false, window, cx);
                cx.notify();
            });
        });
        if hidden {
            click(w, "lamp-effect-segment-2");
            click(w, "color-mode-segment-2");
        }
        if hidden || reconnect {
            assert!(commands.try_recv().is_err());
        }
    }
    let (generation, Command::Lights(lights)) = commands.try_recv().unwrap() else {
        panic!("自动熄灯结束后应应用最新灯效");
    };
    assert_eq!(generation, 4);
    assert!(
        lights
            .zones
            .iter()
            .all(|lamp| lamp.effect == Effect::Breathing && lamp.random)
    );
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn dual_color_effects_align_independent_palettes_and_hide_unused_rows(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    w.simulate_resize(size(px(870.), px(610.)));
    click(w, "灯光");
    for effect in [Effect::Breathing, Effect::Starlight, Effect::Tide] {
        for (random, second) in [(true, None), (false, None), (false, Some(0x3870EB))] {
            w.update(|window, cx| {
                view.update(cx, |ui, cx| {
                    let mut state = ui.state.clone();
                    let zone = Zone {
                        effect,
                        random,
                        second,
                        ..Default::default()
                    };
                    state.lighting = Some(Lighting { zones: [zone; 12] });
                    ui.sync(state, false, window, cx);
                    cx.notify();
                });
            });
            w.run_until_parked();
            let first = w.debug_bounds("swatch");
            let second_row = w.debug_bounds("second-swatch");
            assert_eq!(first.is_some(), !random);
            assert_eq!(
                second_row.is_some(),
                !random && (second.is_some() || effect == Effect::Tide)
            );
            if let (Some(first), Some(second_row)) = (first, second_row) {
                assert!(first.bottom() < second_row.top());
                assert_eq!(first.left(), second_row.left());
                assert_eq!(first.right(), second_row.right());
                assert_eq!(
                    w.debug_bounds("swatch-7").unwrap().top(),
                    w.debug_bounds("swatch-0").unwrap().top()
                );
            }
        }
    }
    assert!(commands.try_recv().is_err());
    click(w, "second-swatch-1");
    let (_, Command::Lights(lights)) = commands.try_recv().unwrap() else {
        panic!("修改副色应自动应用灯效");
    };
    assert!(
        lights
            .zones
            .iter()
            .all(|z| z.color == 0x35D6A0 && z.second == Some(0x44D62C))
    );
    assert!(commands.try_recv().is_err());
}
