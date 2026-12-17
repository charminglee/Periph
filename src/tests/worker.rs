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
        switching: profiles::Switching::default(),
    };
    d.execute(0, Command::Shutdown).unwrap();
    assert!(d.state.stopping);
}
