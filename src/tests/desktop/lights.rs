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
fn lighting_applies_reverse_wave_only_to_selected_zones(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    click(w, "灯光");
    click(w, "zone-1");
    click(w, "multi");
    click(w, "zone-4");
    assert!(w.debug_bounds("preview").is_none());
    click(w, "lamp-effect-segment-4");
    click(w, "reverse");
    w.update(|_, cx| assert_eq!(view.read(cx).selected, (1 << 1) | (1 << 4)));
    assert!(commands.try_recv().is_err());
    click(w, "apply-lights");
    let (_, Command::Lights(lights)) = commands.try_recv().unwrap() else {
        panic!("未收到灯光应用命令");
    };
    for (index, zone) in lights.zones.iter().enumerate() {
        if matches!(index, 1 | 4) {
            assert_eq!(zone.effect, Effect::Wave);
            assert!(zone.reverse);
        } else {
            assert_eq!(*zone, Zone::default());
        }
    }
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn single_zone_preview_uses_the_draft_swatch_without_applying_it(cx: &mut TestAppContext) {
    let (_, w, mut commands) = setup(cx);
    click(w, "灯光");
    click(w, "zone-0");
    click(w, "swatch-1");
    click(w, "preview");
    let (_, Command::Preview { index, color }) = commands.try_recv().unwrap() else {
        panic!("未收到单区预览命令");
    };
    assert_eq!(index, 0);
    assert_eq!(color, [68, 214, 44]);
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn typing_the_first_zones_brightness_applies_it_to_the_whole_selection(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            let mut state = ui.state.clone();
            let zones = &mut state.lighting.as_mut().unwrap().zones;
            zones[0].brightness = 80;
            zones[1].brightness = 30;
            ui.sync(state, false, window, cx);
        });
    });
    click(w, "灯光");
    click(w, "分区亮度-value");
    w.simulate_input("80");
    click(w, "apply-lights");
    let (_, Command::Lights(lights)) = commands.try_recv().unwrap() else {
        panic!("未收到灯光应用命令");
    };
    assert!(lights.zones.iter().all(|zone| zone.brightness == 80));
    assert!(commands.try_recv().is_err());
}
