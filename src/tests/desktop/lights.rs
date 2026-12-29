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
    w.update(|_, cx| assert_eq!(view.read(cx).lamp.effect, Effect::Wave));
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn lighting_applies_reverse_wave_to_the_whole_device(cx: &mut TestAppContext) {
    let (_, w, mut commands) = setup(cx);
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
    click(w, "reverse");
    assert!(commands.try_recv().is_err());
    assert!(w.debug_bounds("apply-lights").unwrap().bottom() <= px(610.));
    click(w, "apply-lights");
    let (_, Command::Lights(lights)) = commands.try_recv().unwrap() else {
        panic!("未收到灯光应用命令");
    };
    assert!(
        lights
            .zones
            .iter()
            .all(|lamp| lamp.effect == Effect::Wave && lamp.reverse)
    );
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn existing_mixed_lighting_changes_only_after_applying_the_new_effect(cx: &mut TestAppContext) {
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
    click(w, "swatch-1");
    assert!(commands.try_recv().is_err());
    w.update(|_, cx| {
        let lights = view.read(cx).state.lighting.as_ref().unwrap();
        assert_eq!(lights.zones[1].effect, Effect::Fire);
        assert_eq!(lights.zones[1].brightness, 30);
    });
    click(w, "apply-lights");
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
        color.update(cx, |input, cx| input.set_value("#123", window, cx));
        view.update(cx, |_, cx| cx.notify());
    });
    click(w, "apply-lights");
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
