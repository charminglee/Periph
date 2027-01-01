use device_core::gamepad::{Input, Model};
use nyui::gpui::NavigationDirection::{Back, Forward};
use nyui::gpui::{self, TestAppContext, px, size};
use tokio::sync::mpsc;

use super::{Connection, Device, Gamepad, GamepadCommand, GamepadSnapshot, Key, Reading, Transport, Update};
use crate::desktop::tests::{click, setup_with_updates, side_button};

fn devices() -> GamepadSnapshot {
    let pad = |id, model: Model, transport| Gamepad {
        id,
        generation: id + 10,
        model,
        name: format!("{} {id}", model.label()),
        transport,
        connection: Connection::Online,
        ..Default::default()
    };
    GamepadSnapshot {
        devices: vec![
            Gamepad {
                edition: Some("《原神》限定版".into()),
                alias: Some("一号".into()),
                name: "一号".into(),
                ..pad(1, Model::DualSense, Transport::Usb)
            },
            pad(2, Model::DualSense, Transport::Bluetooth),
            pad(3, Model::XboxSeries, Transport::Usb),
            pad(4, Model::XboxSeries, Transport::Bluetooth),
        ],
        error:   None,
    }
}

#[gpui::test]
fn gamepad_history_tracks_instances_and_skips_removed_devices(cx: &mut TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let (view, w, mut mouse) = setup_with_updates(cx, rx);
    w.simulate_resize(size(px(870.), px(610.)));
    let mut snapshot = devices();
    tx.try_send(Update::Gamepads(snapshot.clone())).unwrap();
    click(w, "device-switcher");
    click(w, "gamepad-device-4");
    click(w, "gamepad-select-1");
    assert!(w.debug_bounds("一号").is_some());
    assert!(w.debug_bounds("《原神》限定版").is_some());
    click(w, "gamepad-select-2");
    assert!(w.debug_bounds("DualSense 2").is_some());
    assert!(w.debug_bounds("《原神》限定版").is_none());
    side_button(w, Back, "gamepad-select-1");
    w.update(|_, cx| assert_eq!(view.read(cx).device, Device::Gamepad(1)));
    side_button(w, Forward, "gamepad-select-1");
    snapshot.devices.remove(0);
    tx.try_send(Update::Gamepads(snapshot)).unwrap();
    w.run_until_parked();
    w.update(|_, cx| assert_eq!(view.read(cx).device, Device::Gamepad(2)));
    side_button(w, Back, "gamepad-select-2");
    w.update(|_, cx| assert_eq!(view.read(cx).device, Device::Gamepad(4)));
    side_button(w, Back, "gamepad-select-2");
    w.update(|_, cx| assert_eq!(view.read(cx).device, Device::Mouse));
    assert!(mouse.try_recv().is_err());
}

#[gpui::test]
fn renaming_a_single_pad_preserves_its_edition_and_a_new_connection_cancels_the_edit(cx: &mut TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let (view, w, _) = setup_with_updates(cx, rx);
    let (send, mut commands) = mpsc::channel(8);
    w.update(|_, cx| view.update(cx, |ui, _| ui.gamepads.send = send));
    let mut snapshot = devices();
    tx.try_send(Update::Gamepads(snapshot.clone())).unwrap();
    click(w, "device-switcher");
    click(w, "gamepad-device-1");
    click(w, "gamepad-rename");
    w.simulate_input("客厅");
    click(w, "gamepad-save");
    assert!(matches!(commands.try_recv(), Ok((11, GamepadCommand::Rename{id:1,name})) if name=="客厅"));
    snapshot.devices[0].alias = Some("客厅".into());
    snapshot.devices[0].name = "客厅".into();
    tx.try_send(Update::GamepadResult(snapshot.clone(), Ok("已保存".into())))
        .unwrap();
    w.run_until_parked();
    assert!(w.debug_bounds("客厅").is_some());
    assert!(w.debug_bounds("《原神》限定版").is_some());
    click(w, "gamepad-rename");
    snapshot.devices[0].generation += 1;
    tx.try_send(Update::Gamepads(snapshot)).unwrap();
    w.run_until_parked();
    assert!(w.debug_bounds("gamepad-save").is_none());
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn readings_are_isolated_and_cleared_on_disconnect_focus_loss_and_exit(cx: &mut TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let (view, w, _) = setup_with_updates(cx, rx);
    w.simulate_resize(size(px(870.), px(610.)));
    w.update(|window, _| window.activate_window());
    let mut snapshot = devices();
    tx.try_send(Update::Gamepads(snapshot.clone())).unwrap();
    click(w, "device-switcher");
    click(w, "gamepad-device-2");
    let frame = |buttons| Reading {
        input: Some(Input {
            supported: u32::MAX,
            buttons,
            left: [0.25, 0.5],
            right: [-0.75, -1.],
            triggers: [0.25, 0.75],
        }),
        ..Default::default()
    };
    w.update(|_, cx| {
        view.update(cx, |ui, cx| {
            ui.gamepads.readings.insert(1, frame(Key::East.bit()));
            ui.gamepads
                .readings
                .insert(2, frame(Key::South.bit() | Key::L3.bit() | Key::R2.bit()));
            cx.notify();
        });
    });
    w.run_until_parked();
    w.update(|window, _| assert!(window.is_window_active()));
    assert!(w.debug_bounds("gamepad-held-South").is_some());
    assert!(w.debug_bounds("gamepad-held-L3").is_some());
    assert!(w.debug_bounds("gamepad-held-R2").unwrap().bottom() <= px(610.));
    assert!(w.debug_bounds("gamepad-held-East").is_none());
    assert!(w.debug_bounds("gamepad-active-1").is_some());
    assert!(w.debug_bounds("gamepad-active-2").is_some());
    snapshot.devices[1].connection = Connection::Missing;
    tx.try_send(Update::Gamepads(snapshot)).unwrap();
    w.run_until_parked();
    assert!(w.debug_bounds("gamepad-held-South").is_none());
    assert!(w.debug_bounds("gamepad-active-2").is_none());
    assert!(w.debug_bounds("gamepad-active-1").is_some());
    w.update(|_, cx| assert_eq!(view.read(cx).device, Device::Gamepad(2)));
    click(w, "gamepad-select-1");
    assert!(w.debug_bounds("gamepad-held-East").is_some());
    w.deactivate_window();
    w.update(|window, cx| {
        assert!(view.read(cx).gamepads.readings.is_empty());
        window.activate_window();
    });
    w.run_until_parked();
    w.update(|_, cx| {
        view.update(cx, |ui, cx| {
            ui.gamepads.readings.insert(1, frame(Key::East.bit()));
            cx.notify();
        });
    });
    click(w, "device-switcher");
    click(w, "keyboard-device");
    w.update(|_, cx| {
        assert_eq!(view.read(cx).device, Device::Keyboard);
        assert!(view.read(cx).gamepads.readings.is_empty());
    });
}

#[gpui::test]
fn xbox_links_only_compatible_offline_records_and_keeps_the_target_selected(cx: &mut TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let (view, w, _) = setup_with_updates(cx, rx);
    let (send, mut commands) = mpsc::channel(8);
    w.update(|_, cx| view.update(cx, |ui, _| ui.gamepads.send = send));
    let mut snapshot = devices();
    snapshot.devices[1].connection = Connection::Missing;
    snapshot.devices[3].connection = Connection::Missing;
    tx.try_send(Update::Gamepads(snapshot.clone())).unwrap();
    click(w, "device-switcher");
    click(w, "gamepad-device-1");
    assert!(w.debug_bounds("gamepad-link").is_none());
    click(w, "gamepad-select-3");
    click(w, "gamepad-link");
    assert!(w.debug_bounds("gamepad-link-2").is_none());
    click(w, "gamepad-link-4");
    assert!(matches!(
        commands.try_recv(),
        Ok((13, GamepadCommand::Link { id: 3, target: 4 }))
    ));
    snapshot.devices.remove(2);
    let target = &mut snapshot.devices[2];
    target.linked = true;
    target.connection = Connection::Online;
    target.transport = Transport::Usb;
    target.generation += 1;
    tx.try_send(Update::GamepadResult(snapshot, Ok("已关联".into())))
        .unwrap();
    w.run_until_parked();
    w.update(|_, cx| assert_eq!(view.read(cx).device, Device::Gamepad(4)));
    click(w, "gamepad-unlink");
    assert!(matches!(
        commands.try_recv(),
        Ok((15, GamepadCommand::Unlink { id: 4 }))
    ));
}
