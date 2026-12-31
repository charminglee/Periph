use super::*;
use crate::keyboard_sample as sample;

#[test]
fn switch_waits_for_a_complete_snapshot_without_publishing_the_restart() -> Result<()> {
    let initial = sample::snapshot();
    let (tx, mut rx) = watch::channel(initial.clone());
    let target = RestartTarget::for_command(initial.data.as_ref().unwrap(), &KeyboardCommand::SelectSlot(3)).unwrap();
    let mut device = Device {
        state: initial.clone(),
        topology: u64::MAX,
        ..Device::default()
    };
    let mut attempts = 0;
    device.confirm_switch(target, Instant::now() + Duration::from_secs(5), |device| {
        assert!(!rx.has_changed()?);
        attempts += 1;
        match attempts {
            1 => device.disconnect(None),
            2 => {
                device.disconnect(Some("控制接口尚未就绪".into()));
                bail!("控制接口尚未就绪");
            },
            3 => {
                device.state = initial.clone();
                let data = device.state.data.as_mut().unwrap();
                data.active_slot = 3;
                data.params.polling_hz = 1000;
            },
            _ => panic!("已成功读回"),
        }
        Ok(())
    })?;
    assert_eq!(attempts, 3);
    assert_eq!(device.topology, platform::KEYBOARD_TOPOLOGY.load(Relaxed));
    device.publish(&tx);
    let next = rx.borrow_and_update();
    assert_eq!(next.generation, initial.generation + 1);
    assert_eq!(next.connection, Connection::Online);
    assert!(next.error.is_none());
    let data = next.data.as_ref().unwrap();
    assert_eq!(data.active_slot, 3);
    assert_eq!(data.params.polling_hz, 1000);
    Ok(())
}

#[test]
fn switch_reports_a_missing_keyboard_or_unapplied_slot() {
    let initial = sample::snapshot();
    let (tx, rx) = watch::channel(initial.clone());
    let mut device = Device {
        state: initial.clone(),
        ..Device::default()
    };
    let target =
        || RestartTarget::for_command(initial.data.as_ref().unwrap(), &KeyboardCommand::SelectSlot(2)).unwrap();
    let error = device.confirm_switch(target(), Instant::now(), |_| Ok(())).unwrap_err();
    assert!(error.to_string().contains("板载配置不一致"));
    assert_eq!(device.state.data.as_ref().unwrap().active_slot, 1);
    device.publish(&tx);
    assert_eq!(rx.borrow().generation, initial.generation + 1);
    assert!(
        device
            .execute(initial.generation, KeyboardCommand::SetDisplayOff(false))
            .is_err()
    );
    let error = device
        .confirm_switch(target(), Instant::now(), |device| {
            device.disconnect(None);
            Ok(())
        })
        .unwrap_err();
    assert!(error.to_string().contains("未能及时重新连接"));
    assert_eq!(device.state.connection, Connection::Missing);
    assert!(device.state.data.is_none());
}

#[test]
fn snapshots_invalidate_edits_after_changes_or_reconnect() {
    let initial = sample::snapshot();
    let (tx, mut rx) = watch::channel(initial.clone());
    let mut device = Device {
        state: initial.clone(),
        ..Device::default()
    };
    device.publish(&tx);
    assert!(!rx.has_changed().unwrap());
    device.state.data.as_mut().unwrap().active_slot = 2;
    device.publish(&tx);
    assert_eq!(rx.borrow_and_update().generation, 4);
    assert!(
        device
            .execute(3, KeyboardCommand::SelectSlot(1))
            .unwrap_err()
            .to_string()
            .contains("状态已变化")
    );
    device.disconnect(Some("测试".into()));
    device.publish(&tx);
    let lost = rx.borrow_and_update().clone();
    assert_eq!(lost.connection, Connection::Unresponsive);
    assert_eq!(lost.generation, 5);
    assert!(lost.data.is_none() && lost.firmware.is_none());
    assert_eq!(lost.slot_names, initial.slot_names);
    device.disconnect(None);
    device.publish(&tx);
    assert_eq!(rx.borrow().connection, Connection::Missing);
    assert!(rx.borrow().error.is_none());
}

#[test]
fn invalid_names_and_automatic_brightness_writes_are_rejected_offline() {
    let mut device = Device {
        state: sample::snapshot(),
        ..Device::default()
    };
    let before = device.state.clone();
    for name in [" ", "a\rb", "a\nb", &"名".repeat(33)] {
        assert!(
            device
                .execute(
                    3,
                    KeyboardCommand::RenameSlot {
                        slot: 1,
                        name: name.into(),
                    }
                )
                .is_err()
        );
    }
    for slot in [0, 5, 255] {
        assert!(
            device
                .execute(
                    3,
                    KeyboardCommand::RenameSlot {
                        slot,
                        name: "配置".into()
                    }
                )
                .is_err()
        );
    }
    assert!(device.execute(3, KeyboardCommand::SetDisplayOff(true)).is_err());
    assert!(device.execute(3, KeyboardCommand::SetDisplayOff(false)).is_ok());
    assert_eq!(device.state, before);
    device.names_error = Some("原文件损坏".into());
    assert!(
        device
            .execute(
                3,
                KeyboardCommand::RenameSlot {
                    slot: 1,
                    name: "新名称".into(),
                }
            )
            .is_err()
    );
}

#[test]
fn keyboard_file_has_only_labels_and_preserves_crlf() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(".tmp")
        .join(format!("keyboard-test-{}.json", std::process::id()));
    let mut device = Device {
        state: sample::snapshot(),
        ..Device::default()
    };
    device.state.macro_names[0] = "快捷键".into();
    platform::save_json(path.clone(), &device.names().unwrap()).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.replace("\r\n", "").contains('\n'));
    assert!(!text.contains("sequence") && !text.contains("actuation"));
    assert_eq!(Names::load(&path).unwrap().unwrap().macro_names[0], "快捷键");
    fs::write(&path, b"{}").unwrap();
    assert!(Names::load(&path).is_err());
    fs::write(&path, vec![b' '; 16385]).unwrap();
    assert!(Names::load(&path).is_err());
    fs::remove_file(&path).unwrap();
    assert!(Names::load(&path).unwrap().is_none());
}
