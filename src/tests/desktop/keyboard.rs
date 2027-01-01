use device_core::keyboard::{
    Actuation,
    Binding,
    KeyActuation,
    KeyboardCommand,
    KeyboardSnapshot,
    KeyboardState,
    Layer,
    Light,
    LightZone,
    Lighting,
    Limits,
    MacroMode,
    MacroSlot,
    Params,
    Rollover,
};
use nyui::theme::ThemeManager;
use vendor_atk::layout::KEYS;

use super::*;
use crate::Update;

fn snapshot() -> KeyboardSnapshot {
    let light = Light {
        mode: 1,
        mode_name: Some("自定义".into()),
        brightness_percent: 47,
        speed_raw: 51,
        speed_percent: 20,
        colorful: false,
        rgb: [255, 79, 0],
    };
    let keys = KEYS
        .iter()
        .map(|k| {
            (
                k.name.to_owned(),
                KeyActuation {
                    travel_um: 1500,
                    rt:        false,
                    down_um:   500,
                    up_um:     500,
                },
            )
        })
        .collect();
    let actuation = Actuation {
        travel: Limits {
            min_um:  100,
            max_um:  3200,
            step_um: 5,
        },
        rt: Limits {
            min_um:  10,
            max_um:  3200,
            step_um: 5,
        },
        top_deadzone_um: 160,
        bottom_deadzone_um: 160,
        keys,
    };
    let ambient = vendor_atk::lighting::AMBIENT
        .map(|id| (id.to_owned(), light.clone()))
        .into();
    let lighting = Lighting {
        backlight: light.clone(),
        logo: light,
        ambient,
        custom: KEYS.iter().map(|k| (k.name.to_owned(), vec![[1, 2, 3]])).collect(),
    };
    let params = Params {
        win_lock:      false,
        anti_mistouch: true,
        ai_match:      false,
        nkro:          Rollover::Auto,
        nkro_active:   true,
        polling_hz:    8000,
        sleep_minutes: Some(5),
    };
    let bindings = || {
        KEYS.iter()
            .map(|key| {
                (
                    key.name.into(),
                    Binding {
                        raw:    [0, 1],
                        action: Some("Transparent".into()),
                    },
                )
            })
            .collect()
    };
    let macros = (1..=8)
        .map(|slot| MacroSlot {
            slot,
            mode: None,
            count: None,
            steps: Vec::new(),
        })
        .collect();
    KeyboardSnapshot {
        generation: 7,
        connection: Connection::Online,
        firmware: Some("2.12".into()),
        data: Some(KeyboardState {
            active_slot: 2,
            params,
            actuation,
            lighting,
            base: bindings(),
            function: bindings(),
            macros,
        }),
        ..Default::default()
    }
}

fn keyboard(
    cx: &mut TestAppContext,
) -> (
    Entity<Periph>,
    &mut VisualTestContext,
    mpsc::Receiver<(u64, KeyboardCommand)>,
) {
    let (send, commands) = mpsc::channel(8);
    let (view, w, _) = setup_with_devices(cx, async_channel::unbounded().1, send);
    w.update(|window, cx| view.update(cx, |ui, cx| ui.sync_keyboard(snapshot(), None, None, window, cx)));
    click(w, "device-switcher");
    click(w, "keyboard-device");
    (view, w, commands)
}

#[gpui::test]
fn key_log_title_matches_the_onboard_profile_card(cx: &mut TestAppContext) {
    let (view, w, _) = keyboard(cx);
    let inset = |w: &mut VisualTestContext, bounds: gpui::Bounds<gpui::Pixels>| {
        w.update(|window, cx| {
            let heading = bounds.scale(window.scale_factor());
            let surface = ThemeManager::current(cx).colors.surface;
            let card = window
                .painted_quads()
                .into_iter()
                .find(|q| q.bounds.contains(&heading.center()) && q.background.as_solid() == Some(surface))
                .unwrap();
            heading.origin - card.bounds.origin
        })
    };
    for width in [870., 1440.] {
        w.simulate_resize(size(px(width), px(800.)));
        click(w, "配置文件");
        let profile = w.debug_bounds("键盘板载配置").unwrap();
        let expected = inset(w, profile);
        click(w, "键盘测试");
        let heading = w.update(|window, _| {
            gpui::base::test_support::texts(window)
                .into_iter()
                .find(|text| text.text() == "按键日志")
                .unwrap()
                .bounds()
        });
        assert_eq!(inset(w, heading), expected, "width={width}");
        let log = w.debug_bounds("key-test-log").unwrap();
        assert_eq!(log.top() - heading.bottom(), px(14.));
        let first_key = w.debug_bounds("key-test-ESC").unwrap();
        assert_eq!(inset(w, first_key), expected);
        assert!(log.size.height >= px(180.) && log.bottom() <= px(800.), "{log:?}");
        w.update(|_, cx| {
            view.update(cx, |ui, cx| {
                for _ in 0..50 {
                    let now = std::time::Instant::now();
                    ui.key_tester.key(0x2C, true, now);
                    ui.key_tester.key(0x2C, false, now);
                }
                cx.notify();
            });
        });
        w.run_until_parked();
        assert_eq!(w.debug_bounds("key-test-log").unwrap(), log);
        click(w, "key-test-clear");
    }
}

#[gpui::test]
fn key_tester_works_offline_and_keeps_test_keys_away_from_controls(cx: &mut TestAppContext) {
    let (send, mut keyboard) = mpsc::channel(8);
    let (view, w, mut mouse) = setup_with_devices(cx, async_channel::unbounded().1, send);
    w.simulate_resize(size(px(870.), px(610.)));
    click(w, "device-switcher");
    click(w, "keyboard-device");
    click(w, "键盘测试");
    let title = w.debug_bounds("page-title").unwrap();
    let help = w.debug_bounds("键盘测试说明").unwrap();
    assert_eq!(help.left() - title.right(), px(4.));
    assert!((help.center().y - title.center().y).abs() <= px(1.));
    let board = w.debug_bounds("key-test-board").unwrap();
    let log = w.debug_bounds("key-test-log").unwrap();
    assert!(board.right() < px(870.) && board.bottom() < log.top());
    assert!(log.bottom() < px(610.) && log.size.height >= px(30.), "{log:?}");
    assert!(board.contains(&w.debug_bounds("key-test-NumEnter").unwrap().center()));
    w.update(|window, cx| {
        assert!(view.read(cx).test_focus.is_focused(window));
        view.update(cx, |ui, cx| {
            ui.key_tester.key(0x41, true, std::time::Instant::now());
            cx.notify();
        });
    });
    w.simulate_keystrokes("tab shift-tab space enter");
    w.run_until_parked();
    w.update(|window, cx| {
        assert!(view.read(cx).test_focus.is_focused(window));
        assert!(view.read(cx).key_tester.ticking());
    });
    click(w, "key-test-layout-segment-1");
    assert!(w.debug_bounds("key-test-FN").is_some());
    assert!(w.debug_bounds("key-test-NumEnter").is_none());
    click(w, "key-test-clear");
    assert!(w.debug_bounds("key-test-log").is_some());
    click(w, "键盘测试说明");
    assert!(w.debug_bounds("键盘测试说明-content").is_some());
    w.simulate_keystrokes("escape");
    w.run_until_parked();
    assert!(w.debug_bounds("键盘测试说明-content").is_none());
    assert!(w.debug_bounds("key-test-FN").is_some());
    w.update(|_, cx| assert!(!view.read(cx).key_tester.ticking()));
    w.simulate_resize(size(px(1440.), px(850.)));
    w.run_until_parked();
    let log = w.debug_bounds("key-test-log").unwrap();
    assert!(w.debug_bounds("key-test-board").unwrap().right() < log.left());
    click(w, "设备概览");
    assert!(w.debug_bounds("keyboard-reconnect").is_some());
    w.update(|window, cx| assert!(!view.read(cx).test_focus.is_focused(window)));
    assert!(mouse.try_recv().is_err() && keyboard.try_recv().is_err());
}

#[gpui::test]
fn device_switcher_keeps_views_independent_and_refreshes_both(cx: &mut TestAppContext) {
    let (send, mut commands) = mpsc::channel(8);
    let (updates, rx) = async_channel::unbounded();
    let (view, w, mut mouse) = setup_with_devices(cx, rx, send);
    w.simulate_resize(size(px(870.), px(610.)));
    click(w, "性能");
    click(w, "device-switcher");
    click(w, "keyboard-device");
    assert!(w.debug_bounds("触发").is_some());
    assert!(w.debug_bounds("电池").is_none());
    click(w, "keyboard-reconnect");
    assert!(matches!(mouse.try_recv(), Ok((3, Command::Refresh))));
    assert_eq!(commands.try_recv().unwrap(), (0, KeyboardCommand::Refresh));
    updates
        .try_send(Update::KeyboardResult(Box::new(snapshot()), Ok(String::new()), None))
        .unwrap();
    click(w, "参数");
    click(w, "atk-display-off");
    assert!(commands.try_recv().is_err());
    click(w, "atk-win");
    assert!(w.debug_bounds("atk-switch-pending").is_none());
    assert!(matches!(
        commands.try_recv(),
        Ok((
            7,
            KeyboardCommand::SetParams(Params {
                win_lock: true,
                polling_hz: 8000,
                ..
            })
        ))
    ));
    click(w, "device-switcher");
    click(w, "current-device");
    w.update(|_, cx| assert_eq!(view.read(cx).page, 1));
    click(w, "device-switcher");
    click(w, "keyboard-device");
    assert!(w.debug_bounds("atk-win").is_some());
    updates.try_send(Update::KeyboardDisconnected("离线".into())).unwrap();
    w.run_until_parked();
    assert!(w.debug_bounds("keyboard-reconnect").is_some());
    assert!(w.debug_bounds("atk-win").is_none());
}

#[gpui::test]
fn disabled_trigger_thumb_stays_opaque_over_both_track_colors(cx: &mut TestAppContext) {
    let (_, w, _) = keyboard(cx);
    click(w, "触发");
    let colors = |w: &mut VisualTestContext| {
        let area = w.debug_bounds("atk-track").unwrap();
        w.update(|window, _| {
            let scale = window.scale_factor();
            let quads = window.painted_quads();
            let area = area.scale(scale);
            let thumb = quads
                .iter()
                .find(|q| area.contains(&q.bounds.center()) && q.bounds.size == size(px(16.), px(16.)).scale(scale))
                .unwrap();
            let track = quads
                .iter()
                .find(|q| {
                    q.bounds.contains(&thumb.bounds.center())
                        && q.bounds.size.height == px(12.).scale(scale)
                        && q.bounds.size.width > area.size.width * 0.9
                })
                .unwrap();
            (
                thumb.background.as_solid().unwrap(),
                quads
                    .iter()
                    .find(|q| q.bounds == thumb.bounds && q.border_color.a > 0.)
                    .unwrap()
                    .border_color,
                track.background.as_solid().unwrap(),
            )
        })
    };
    let enabled = colors(w);
    click(w, "atk-none");
    let (thumb, border, track) = colors(w);
    assert_eq!((thumb.a, border.a, track.a), (1., 1., 1.));
    assert!(thumb.l < enabled.0.l && track.l < enabled.2.l);
    click(w, "atk-wasd");
    assert_eq!(colors(w), enabled);
}

#[gpui::test]
fn trigger_is_a_draft_and_only_selected_keys_are_updated(cx: &mut TestAppContext) {
    let (_, w, mut commands) = keyboard(cx);
    click(w, "触发");
    click(w, "atk-none");
    click(w, "atk-key-W");
    click(w, "atk-rt");
    click(w, "atk-trigger-cancel");
    click(w, "atk-trigger-save");
    assert!(commands.try_recv().is_err());
    click(w, "atk-rt");
    let bounds = w.debug_bounds("atk-track").unwrap();
    w.simulate_click(
        gpui::point(bounds.left() + px(10.), bounds.top() + px(14.)),
        Default::default(),
    );
    click(w, "atk-trigger-save");
    let (7, KeyboardCommand::SetActuation(act)) = commands.try_recv().unwrap() else {
        panic!()
    };
    assert_eq!(act.keys["W"].travel_um, 160);
    assert!(act.keys["W"].rt);
    assert_eq!(act.keys["A"].travel_um, 1500);
    assert!(!act.keys["A"].rt);
    assert_eq!(act.keys.len(), 68);
}

#[gpui::test]
fn keymap_compares_native_codes_instead_of_display_names(cx: &mut TestAppContext) {
    let (view, w, _) = keyboard(cx);
    let mut next = snapshot();
    let base = &mut next.data.as_mut().unwrap().base;
    for (key, raw) in [
        ("-", [0, 0x2D]),
        ("=", [0, 0x2E]),
        ("CAPS", [0, 0x39]),
        ("PGUP", [0, 0x4B]),
        ("RCTRL", [0, 0xE4]),
        ("FN", [0x52, 0x21]),
        ("LCTRL", [0, 0xE4]),
        ("DEL", [0x77, 0]),
    ] {
        base.insert(
            key.into(),
            Binding {
                raw,
                action: vendor_atk::keymap::action(raw).map(str::to_owned),
            },
        );
    }
    w.update(|window, cx| view.update(cx, |ui, cx| ui.sync_keyboard(next, None, None, window, cx)));
    click(w, "按键映射");
    w.update(|window, _| {
        for key in ["-", "=", "CAPS", "PGUP", "RCTRL", "FN"] {
            let id = format!("atk-key-{key}");
            let button = window.find(id);
            assert_eq!(button.label().unwrap().trim(), key);
        }
        assert_eq!(window.find("atk-key-LCTRL").label(), Some("LCTRL RCtrl"));
        assert_eq!(window.find("atk-key-DEL").label(), Some("DEL M1"));
    });
}

#[gpui::test]
fn fn_mapping_uses_physical_target_and_rejects_empty_macro(cx: &mut TestAppContext) {
    let (_, w, mut commands) = keyboard(cx);
    click(w, "按键映射");
    click(w, "atk-layer-segment-1");
    click(w, "atk-key-DEL");
    click(w, "atk-bind-M1");
    assert!(commands.try_recv().is_err());
    click(w, "atk-bind-LeftClick");
    assert_eq!(
        commands.try_recv().unwrap(),
        (
            7,
            KeyboardCommand::SetKeyBinding {
                layer: Layer::Fn,
                key:   "DEL".into(),
                raw:   [0, 209],
            }
        )
    );
}

#[gpui::test]
fn shortcut_uses_an_empty_macro_only_after_explicit_save(cx: &mut TestAppContext) {
    let (view, w, mut commands) = keyboard(cx);
    click(w, "按键映射");
    click(w, "record-shortcut");
    w.simulate_keystrokes("ctrl-shift-k");
    click(w, "atk-set-key");
    assert!(commands.try_recv().is_err());
    w.update(|_, cx| assert_eq!(view.read(cx).keyboard.sequence.read(cx).value(), "Ctrl+Shift+K"));
    click(w, "atk-stop-3");
    click(w, "atk-save-macro");
    assert!(
        matches!(commands.try_recv(),Ok((7,KeyboardCommand::SaveMacro{slot:1,sequence,mode:MacroMode::FinishRoundOnNextPress,count:1,..})) if sequence=="Ctrl+Shift+K")
    );
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            ui.sync_keyboard(snapshot(), Some(Err("失败".into())), Some(1), window, cx)
        })
    });
    click(w, "atk-save-macro");
    assert!(commands.try_recv().is_ok());
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            ui.sync_keyboard(snapshot(), Some(Ok("已保存".into())), Some(1), window, cx)
        })
    });
    w.run_until_parked();
    assert!(w.debug_bounds("atk-macro-1").is_some());
    assert!(w.debug_bounds("atk-save-macro").is_none());
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn off_is_first_in_every_light_zone_and_keeps_its_firmware_id(cx: &mut TestAppContext) {
    let (view, w, mut commands) = keyboard(cx);
    click(w, "灯光");
    for (tab, zone, off, next, mode) in [
        (
            "atk-light-tabs-segment-0",
            LightZone::Backlight,
            "atk-mode-0",
            "atk-mode-1",
            0,
        ),
        (
            "atk-light-tabs-segment-1",
            LightZone::Logo,
            "atk-mode-4",
            "atk-mode-0",
            4,
        ),
        (
            "atk-light-tabs-segment-2",
            LightZone::AllAmbient,
            "atk-mode-4",
            "atk-mode-0",
            4,
        ),
    ] {
        click(w, tab);
        let first = w.debug_bounds(off).unwrap();
        let second = w.debug_bounds(next).unwrap();
        assert_eq!(first.top(), second.top());
        assert!(first.right() < second.left());
        click(w, off);
        let (_, KeyboardCommand::SetLight { zone: target, light }) = commands.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!((target, light.mode), (zone, mode));
        w.update(|window, cx| {
            view.update(cx, |ui, cx| {
                ui.sync_keyboard(snapshot(), Some(Ok(String::new())), None, window, cx)
            })
        });
    }
}

#[gpui::test]
fn keyboard_light_controls_follow_the_selected_effect_and_zone(cx: &mut TestAppContext) {
    let (view, w, mut commands) = keyboard(cx);
    click(w, "灯光");
    let check = |w: &mut VisualTestContext, mode, colorful, expected: &[&str]| {
        let mut next = snapshot();
        let lights = &mut next.data.as_mut().unwrap().lighting;
        for light in [&mut lights.backlight, &mut lights.logo]
            .into_iter()
            .chain(lights.ambient.values_mut())
        {
            light.mode = mode;
            light.colorful = colorful;
        }
        w.update(|window, cx| view.update(cx, |ui, cx| ui.sync_keyboard(next, None, None, window, cx)));
        w.run_until_parked();
        for selector in ["亮度", "速度", "atk-colorful", "atk-palette"] {
            assert_eq!(
                w.debug_bounds(selector).is_some(),
                expected.contains(&selector),
                "mode={mode} {selector}"
            );
        }
    };
    check(w, 0, false, &[]);
    check(w, 10, false, &[]);
    for mode in 1..=5 {
        check(w, mode, false, &["亮度", "atk-palette"]);
    }
    for mode in [6, 7, 8, 9, 11, 26, 28] {
        check(w, mode, false, &["亮度", "速度", "atk-palette"]);
    }
    for mode in [13, 14, 19, 23, 25] {
        check(w, mode, false, &["亮度", "速度"]);
    }
    check(w, 30, false, &["亮度"]);
    for mode in [31, 36, 39, 41] {
        check(w, mode, false, &["亮度", "速度", "atk-colorful", "atk-palette"]);
        check(w, mode, true, &["亮度", "速度", "atk-colorful"]);
    }
    for tab in ["atk-light-tabs-segment-1", "atk-light-tabs-segment-2"] {
        click(w, tab);
        for mode in [0, 1] {
            check(w, mode, false, &["亮度", "速度"]);
        }
        check(w, 2, false, &["亮度", "速度", "atk-palette"]);
        check(w, 3, false, &["亮度", "atk-palette"]);
        for mode in [4, 5, 6] {
            check(w, mode, false, &[]);
        }
    }
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn full_color_hides_the_palette_and_keeps_the_fixed_color_until_disabled(cx: &mut TestAppContext) {
    let (view, w, mut commands) = keyboard(cx);
    click(w, "灯光");
    let mut next = snapshot();
    next.data.as_mut().unwrap().lighting.backlight.mode = 41;
    w.update(|window, cx| view.update(cx, |ui, cx| ui.sync_keyboard(next.clone(), None, None, window, cx)));
    for enabled in [true, false] {
        click(w, "atk-colorful");
        let (_, KeyboardCommand::SetLight { zone, light }) = commands.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!(
            (zone, light.mode, light.rgb, light.colorful),
            (LightZone::Backlight, 41, [255, 79, 0], enabled)
        );
        next.data.as_mut().unwrap().lighting.backlight = light;
        w.update(|window, cx| {
            view.update(cx, |ui, cx| {
                ui.sync_keyboard(next.clone(), Some(Ok(String::new())), None, window, cx)
            })
        });
        w.run_until_parked();
        assert_eq!(w.debug_bounds("atk-palette").is_none(), enabled);
        assert!(commands.try_recv().is_err());
    }
    click(w, "atk-palette-0");
    let (_, KeyboardCommand::SetLight { zone, light }) = commands.try_recv().unwrap() else {
        panic!()
    };
    assert_eq!(
        (zone, light.rgb, light.colorful),
        (LightZone::Backlight, [19, 168, 168], false)
    );
}

#[gpui::test]
fn light_speed_uses_the_selected_zones_native_steps(cx: &mut TestAppContext) {
    let (view, w, mut commands) = keyboard(cx);
    click(w, "灯光");
    let mut next = snapshot();
    let lighting = &mut next.data.as_mut().unwrap().lighting;
    lighting.backlight.mode = 6;
    lighting.logo.mode = 2;
    for (tab, zone, max) in [
        ("atk-light-tabs-segment-0", LightZone::Backlight, 255u8),
        ("atk-light-tabs-segment-1", LightZone::Logo, 100),
        ("atk-light-tabs-segment-2", LightZone::AllAmbient, 100),
    ] {
        w.update(|window, cx| {
            view.update(cx, |ui, cx| {
                ui.sync_keyboard(next.clone(), Some(Ok(String::new())), None, window, cx)
            })
        });
        click(w, tab);
        let row = w.debug_bounds("速度").unwrap();
        let mut position = row.center();
        position.y = row.bottom() - px(3.);
        w.simulate_click(position, Default::default());
        w.run_until_parked();
        let (_, KeyboardCommand::SetLight { zone: target, light }) = commands.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!(target, zone);
        assert_eq!(light.speed_raw, u16::from(max).div_ceil(2) as u8);
        assert_eq!(light.speed_percent, if max == 255 { 51 } else { 50 });
    }
}

#[gpui::test]
fn custom_colors_only_send_painted_keys_and_ambient_uses_firmware_zone(cx: &mut TestAppContext) {
    let (view, w, mut commands) = keyboard(cx);
    click(w, "灯光");
    click(w, "atk-key-SPACE");
    assert!(commands.try_recv().is_err());
    click(w, "atk-paint-save");
    assert_eq!(
        commands.try_recv().unwrap(),
        (
            7,
            KeyboardCommand::SetCustomKeyColors([("SPACE".into(), [255, 79, 0])].into())
        )
    );
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            ui.sync_keyboard(snapshot(), Some(Ok(String::new())), None, window, cx)
        })
    });
    click(w, "atk-light-tabs-segment-2");
    click(w, "atk-region-1");
    click(w, "atk-mode-5");
    assert!(matches!(
        commands.try_recv(),
        Ok((
            7,
            KeyboardCommand::SetLight {
                zone:  LightZone::Ambient(4),
                light: Light { mode: 5, .. },
            }
        ))
    ));
}

#[gpui::test]
fn recorded_steps_do_not_leak_across_macro_libraries(cx: &mut TestAppContext) {
    let (view, w, mut commands) = keyboard(cx);
    click(w, "宏");
    click(w, "atk-macro-3");
    click(w, "record");
    click(w, "record-area");
    click(w, "stop-record");
    click(w, "insert-Ctrl+C");
    assert!(w.debug_bounds("atk-valid").is_some());
    w.update(|_, cx| {
        let ui = view.read(cx);
        let text = ui.keyboard.sequence.read(cx).value();
        assert!(text.contains("+M1") && text.contains("-M1") && text.contains("Ctrl+C"));
        assert!(ui.sequence.read(cx).value().is_empty());
    });
    click(w, "back-macros");
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn profiles_show_only_onboard_slots_and_edit_local_names(cx: &mut TestAppContext) {
    let (_, w, mut commands) = keyboard(cx);
    click(w, "配置文件");
    assert!(w.debug_bounds("capture").is_none());
    assert!(w.debug_bounds("overwrite").is_none());
    let active = w.debug_bounds("atk-active").unwrap();
    let switch = w.debug_bounds("atk-select-3").unwrap();
    w.update(|window, cx| {
        let theme = ThemeManager::current(cx);
        assert_eq!(active.size.height, theme.metrics.control_height);
        assert_eq!(switch.size.height, active.size.height);
        let bounds = active.scale(window.scale_factor());
        assert!(
            window
                .painted_quads()
                .iter()
                .any(|q| q.bounds == bounds && q.background.as_solid() == Some(theme.colors.accent))
        );
    });
    click(w, "atk-active");
    assert!(commands.try_recv().is_err());
    click(w, "atk-rename-3");
    w.simulate_input("测试配置");
    click(w, "atk-confirm-name");
    assert_eq!(
        commands.try_recv().unwrap(),
        (
            7,
            KeyboardCommand::RenameSlot {
                slot: 3,
                name: "测试配置".into(),
            }
        )
    );
}

#[gpui::test]
fn macro_limit_and_drafts_survive_navigation_and_device_switches(cx: &mut TestAppContext) {
    let (view, w, mut commands) = keyboard(cx);
    click(w, "触发");
    click(w, "atk-none");
    click(w, "atk-key-D");
    click(w, "atk-rt");
    click(w, "宏");
    click(w, "atk-macro-6");
    click(w, "insert-M2");
    click(w, "atk-repeat-count");
    w.simulate_keystrokes("ctrl-a");
    w.simulate_input("250");
    click(w, "atk-save-macro");
    assert!(commands.try_recv().is_err());
    click(w, "device-switcher");
    click(w, "current-device");
    click(w, "宏");
    click(w, "new-macro");
    click(w, "insert-M1");
    click(w, "device-switcher");
    click(w, "keyboard-device");
    w.update(|_, cx| {
        let ui = view.read(cx);
        assert_eq!(ui.sequence.read(cx).value(), "M1");
        assert_eq!(ui.keyboard.sequence.read(cx).value(), "M2");
    });
    click(w, "atk-repeat-count");
    w.simulate_keystrokes("ctrl-a");
    w.simulate_input("249");
    click(w, "atk-save-macro");
    assert!(matches!(
        commands.try_recv(),
        Ok((
            7,
            KeyboardCommand::SaveMacro {
                slot: 6,
                count: 249,
                ..
            }
        ))
    ));
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            ui.sync_keyboard(snapshot(), Some(Ok("已保存".into())), Some(6), window, cx)
        })
    });
    click(w, "触发");
    click(w, "atk-trigger-save");
    let (7, KeyboardCommand::SetActuation(act)) = commands.try_recv().unwrap() else {
        panic!()
    };
    assert!(act.keys["D"].rt);
    assert!(!act.keys["W"].rt);
}

#[gpui::test]
fn key_grid_tracks_physical_rows_and_fits_at_minimum_width(cx: &mut TestAppContext) {
    let (_, w, mut commands) = keyboard(cx);
    w.simulate_resize(size(px(870.), px(610.)));
    click(w, "触发");
    let esc = w.debug_bounds("atk-key-ESC").unwrap();
    let space = w.debug_bounds("atk-key-SPACE").unwrap();
    assert!(space.size.width > esc.size.width * 6.);
    let end = w.debug_bounds("atk-key-DEL").unwrap().right();
    assert!(end <= px(852.));
    assert_eq!(w.debug_bounds("atk-reset-trigger").unwrap().right(), end);
    for name in ["atk-key-INS", "atk-key-PGUP", "atk-key-PGDN", "atk-key-RIGHT"] {
        assert!((w.debug_bounds(name).unwrap().right() - end).abs() <= px(1.));
    }
    click(w, "宏");
    let first = w.debug_bounds("atk-macro-1").unwrap();
    let second = w.debug_bounds("atk-macro-2").unwrap();
    assert!(first.right() < second.left() && second.right() <= px(852.));
    click(w, "atk-macro-1");
    assert!(w.debug_bounds("atk-save-macro").unwrap().right() <= px(852.));
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn overview_wordmarks_align_to_the_top_of_each_card(cx: &mut TestAppContext) {
    let (_, w, _) = keyboard(cx);
    let measure = |w: &mut VisualTestContext, name, model, info| {
        w.run_until_parked();
        let bounds = w.debug_bounds(name).unwrap();
        let area = w.debug_bounds("product-wordmark").unwrap();
        assert_eq!(bounds.origin, area.origin);
        assert_eq!(bounds.size.height, area.size.height);
        let width = if name == "atk-wordmark" { 41.5 } else { 88.5 };
        assert!((bounds.size.width - px(width)).abs() <= px(0.5), "{bounds:?}");
        let title = w.debug_bounds(model).unwrap();
        let info = w.debug_bounds(info).unwrap();
        let photo = w.debug_bounds("product-photo").unwrap();
        let state = w.debug_bounds("product-status").unwrap();
        assert_eq!(bounds.left(), title.left());
        assert_eq!(title.left(), info.left());
        assert_eq!(info.left(), state.left());
        assert_eq!(title.top(), area.bottom() + px(12.));
        assert_eq!(info.top(), title.bottom() + px(8.));
        assert_eq!(state.top(), info.bottom() + px(24.));
        assert!((photo.left() - title.right() - px(24.)).abs() <= px(0.5));
        assert!(title.size.height <= px(39.), "{model} {title:?}");
        w.update(|window, _| {
            let scale = window.scale_factor();
            let logo = bounds.scale(scale);
            let card = window
                .painted_quads()
                .into_iter()
                .find(|q| {
                    q.bounds.contains(&logo.center()) && q.background.as_solid() == Some(gpui::rgb(0x111111).into())
                })
                .unwrap();
            let inset = logo.origin - card.bounds.origin;
            let expected = if window.viewport_size().width < px(980.) {
                gpui::point(px(25.), px(54.))
            } else {
                gpui::point(px(35.), px(50.5))
            };
            assert_eq!(inset, expected.scale(scale));
            assert_eq!(logo.size.height, px(14.).scale(scale));
            let bottom = card.bounds.bottom() - state.bottom().scale(scale);
            assert!((inset.y - bottom).0.abs() <= scale);
            assert!((card.bounds.center().y - photo.center().y.scale(scale)).0.abs() <= scale);
            assert!((card.bounds.right() - photo.right().scale(scale) - inset.x).0.abs() <= scale);
        });
        (title, photo)
    };
    for width in [870., 980., 1040., 1044., 1280., 1600.] {
        w.simulate_resize(size(px(width), px(800.)));
        let (atk_name, atk) = measure(w, "atk-wordmark", vendor_atk::MODEL, "USB · 有线连接 · 固件 v2.12");
        click(w, "device-switcher");
        click(w, "current-device");
        let (razer_name, razer) = measure(
            w,
            "razer-wordmark",
            "Basilisk V3 Pro 35K 幻影白",
            "HyperSpeed · 2.4 GHz",
        );
        assert_eq!(atk_name.origin, razer_name.origin);
        assert_eq!(atk.right(), razer.right());
        assert!((razer_name.size.width - atk_name.size.width - (atk.size.width - razer.size.width)).abs() <= px(1.));
        assert!(atk.size.width >= px(270.) && atk.size.width <= px(450.));
        assert!(razer.size.height >= px(208.) && razer.size.height <= px(248.));
        assert!(atk.size.width > atk.size.height * 2.5);
        assert!(razer.size.height > razer.size.width);
        click(w, "device-switcher");
        click(w, "keyboard-device");
    }
}

#[gpui::test]
fn wrapping_device_details_keep_the_photo_size_and_row_gaps(cx: &mut TestAppContext) {
    let (view, w, _) = keyboard(cx);
    w.simulate_resize(size(px(870.), px(610.)));
    w.run_until_parked();
    let first = w.debug_bounds("product-photo").unwrap();
    let mut next = snapshot();
    next.firmware = Some("2.12 · build 20261231 · USB Keyboard Firmware · Release Candidate 12".into());
    w.update(|window, cx| view.update(cx, |ui, cx| ui.sync_keyboard(next, None, None, window, cx)));
    w.run_until_parked();
    let info = w
        .debug_bounds("USB · 有线连接 · 固件 v2.12 · build 20261231 · USB Keyboard Firmware · Release Candidate 12")
        .unwrap();
    let photo = w.debug_bounds("product-photo").unwrap();
    let status = w.debug_bounds("已连接").unwrap();
    assert!(info.size.height >= px(42.));
    assert_eq!(info.top(), w.debug_bounds(vendor_atk::MODEL).unwrap().bottom() + px(8.));
    assert_eq!(status.top(), info.bottom() + px(24.));
    assert_eq!(photo.size, first.size);
    assert_eq!(photo.right(), first.right());
    assert!(photo.top() > first.top());
    assert_eq!(
        photo.center().y,
        (w.debug_bounds("atk-wordmark").unwrap().top() + status.bottom()) / 2.
    );
    assert_eq!(photo.left(), info.right() + px(24.));
}

#[gpui::test]
fn overview_pills_keep_the_dashboard_open_and_respect_the_snapshot(cx: &mut TestAppContext) {
    let (view, w, mut commands) = keyboard(cx);
    assert!(w.debug_bounds("atk-switch-pending").is_none());
    click(w, "atk-rate-1000");
    assert!(w.debug_bounds("atk-switch-pending").is_some());
    assert!(matches!(
        commands.try_recv(),
        Ok((
            7,
            KeyboardCommand::SetParams(Params {
                polling_hz: 1000,
                anti_mistouch: true,
                ..
            })
        ))
    ));
    let mut next = snapshot();
    next.generation = 8;
    next.data.as_mut().unwrap().params.polling_hz = 1000;
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            ui.sync_keyboard(next, Some(Ok(String::new())), None, window, cx)
        })
    });
    assert!(w.debug_bounds("atk-switch-pending").is_none());
    click(w, "atk-overview-slot-3");
    assert!(w.debug_bounds("atk-switch-pending").is_some());
    assert_eq!(commands.try_recv().unwrap(), (8, KeyboardCommand::SelectSlot(3)));
    assert!(w.debug_bounds("go-trigger").is_none());
    click(w, "触发");
    assert!(w.debug_bounds("atk-all").is_some());
}

#[gpui::test]
fn shortcut_skips_bound_empty_slots_and_foreign_updates_preserve_a_draft(cx: &mut TestAppContext) {
    let (view, w, mut commands) = keyboard(cx);
    let mut next = snapshot();
    let state = next.data.as_mut().unwrap();
    state.base.get_mut("DEL").unwrap().raw = [0x77, 0];
    state.function.get_mut("Q").unwrap().raw = [0x77, 1];
    w.update(|window, cx| view.update(cx, |ui, cx| ui.sync_keyboard(next.clone(), None, None, window, cx)));
    click(w, "按键映射");
    click(w, "atk-bind-Ctrl+C");
    click(w, "atk-set-key");
    w.update(|_, cx| assert_eq!(view.read(cx).keyboard.editing_macro, Some(3)));
    next.generation += 1;
    next.data.as_mut().unwrap().macros[4].steps = vendor_atk::macros::parse_sequence("A").unwrap();
    w.update(|window, cx| view.update(cx, |ui, cx| ui.sync_keyboard(next, None, None, window, cx)));
    w.update(|_, cx| {
        let k = &view.read(cx).keyboard;
        assert_eq!(k.editing_macro, Some(3));
        assert_eq!(k.sequence.read(cx).value(), "Ctrl+C");
    });
    click(w, "back-macros");
    click(w, "atk-macro-1");
    click(w, "insert-M1");
    assert!(w.debug_bounds("atk-bound-macro").is_some());
    click(w, "atk-save-macro");
    assert!(commands.try_recv().is_err());
}
