use super::*;

#[test]
fn disconnect_clears_device_data_and_rejects_stale_writes() {
    let state = Snapshot {
        connection: Connection::Online,
        generation: 7,
        idle: true,
        lights_hidden: true,
        preview_zone: Some(1),
        values: Readings {
            battery: Some(0),
            polling: Some(500),
            ..Default::default()
        },
        lighting: Some(Default::default()),
        ..Default::default()
    };
    let mut d = Device {
        mouse: None,
        state,
        lamps: Lamps::default(),
        player: Default::default(),
        switching: profiles::Switching::default(),
    };
    d.disconnect(Connection::Missing, None);
    assert_eq!(d.state.generation, 8);
    assert!(!d.state.idle && !d.state.lights_hidden && d.state.preview_zone.is_none());
    assert!(d.state.lighting.is_none());
    assert_eq!(d.state.values, Readings::default());
    let cmd = Command::Apply(Setting::Polling(125));
    assert!(
        d.execute(7, cmd.clone())
            .unwrap_err()
            .to_string()
            .contains("连接已改变")
    );
    assert!(
        d.execute(8, cmd)
            .unwrap_err()
            .to_string()
            .contains("未连接")
    );
    d.disconnect(Connection::Unresponsive, None);
    assert_eq!(d.state.generation, 8);
}

#[test]
fn shutdown_works_without_a_connected_device() {
    let mut d = Device {
        mouse: None,
        state: Snapshot::default(),
        lamps: Lamps::default(),
        player: Default::default(),
        switching: profiles::Switching::default(),
    };
    d.execute(0, Command::Shutdown).unwrap();
    assert!(d.state.stopping);
}

#[test]
fn shutdown_and_disconnect_interrupt_waits_and_release_local_input() {
    use device_core::buttons::Button;
    use device_core::macros::{Input, Macro, Playback, Step};

    for disconnect in [true, false] {
        let mut device = Device {
            mouse:     None,
            state:     Snapshot::default(),
            lamps:     Lamps::default(),
            player:    Default::default(),
            switching: Default::default(),
        };
        let m = Macro {
            id:       1,
            name:     "点击".into(),
            playback: Playback::Toggle,
            sequence: "+M1 65535ms -M1".into(),
        };
        let (tx, rx) = std::sync::mpsc::channel();
        device
            .player
            .press(Button::Back, &m, move |step| Ok(tx.send(step)?))
            .unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            Step::Down(Input::Mouse(1))
        );
        if disconnect {
            device.disconnect(Connection::Missing, None);
        } else {
            device.execute(0, Command::Shutdown).unwrap();
        }
        assert_eq!(rx.try_recv().unwrap(), Step::Up(Input::Mouse(1)));
        assert!(rx.try_recv().is_err());
    }
}
