use super::*;
use device_core::{Dpi, Stages, profiles::Profile};

#[test]
fn profile_key_switches_only_on_release() {
    let mut switching = Switching::default();
    let releases: Vec<_> = [false, true, true, true, false, false, true, false]
        .into_iter()
        .enumerate()
        .filter_map(|(i, down)| switching.released(down).then_some(i))
        .collect();
    assert_eq!(releases, [4, 7]);
}

#[test]
fn profile_key_owns_only_the_mode_it_enabled() {
    let mut switching = Switching::default();
    let mut driver = false;
    let mut changes = Vec::new();
    let mut set_mode = |on| {
        if driver == on {
            return Ok(false);
        }
        driver = on;
        changes.push(on);
        Ok(true)
    };
    switching.sync_key_mode(true, &mut set_mode).unwrap();
    switching.reset_program();
    switching.sync_key_mode(true, &mut set_mode).unwrap();
    switching.sync_key_mode(false, &mut set_mode).unwrap();
    assert_eq!(changes, [true, false]);

    switching.sync_key_mode(true, |_| Ok(false)).unwrap();
    switching
        .sync_key_mode(false, |_| panic!("不应恢复其他程序设置的模式"))
        .unwrap();
}

#[test]
fn entering_key_mode_ignores_the_receivers_empty_report() {
    let mut switching = Switching::default();
    assert!(!switching.released(true));
    switching.sync_key_mode(true, |_| Ok(true)).unwrap();
    assert!(!switching.released(false));
    assert!(!switching.released(true));
    switching.sync_key_mode(true, |_| Ok(false)).unwrap();
    assert!(switching.released(false));
}

#[test]
fn foreground_must_be_stable_and_switches_only_once() {
    let lib = Library {
        automatic_slot: Some(1),
        manual: Some(1),
        profiles: vec![Profile {
            id: 2,
            name: "工作".into(),
            programs: vec!["edit.exe".into()],
            preset: Preset::default(),
        }],
        ..Default::default()
    };
    let mut switch = Switching::default();
    for (app, want) in [
        ("edit.exe", None),
        ("edit.exe", Some(2)),
        ("edit.exe", None),
        ("taskmgr.exe", None),
        ("edit.exe", None),
        ("edit.exe", Some(2)),
        ("calc.exe", None),
        ("calc.exe", Some(1)),
        ("calc.exe", None),
    ] {
        assert_eq!(switch.update(app.into(), &lib), want);
    }
}

#[test]
fn board_subset_skips_global_settings_and_unchanged_values() {
    use Setting::*;
    let current = [Brightness(40), Polling(500), Sleep(5)];
    let target = [Brightness(40), Polling(125), Sleep(5)];
    assert_eq!(
        setting_changes(&current, &target, false).unwrap(),
        [(Polling(500), Polling(125))]
    );
    assert!(setting_changes(&current, &target, true).unwrap().is_empty());
    assert!(setting_changes(&current, &[Smart(true)], false).is_err());
}

#[test]
fn stage_table_precedes_temporary_dpi_even_when_dpi_matches() {
    let dpi = Dpi { x: 700, y: 730 };
    let first = Setting::Stages(Stages {
        active: 0,
        values: vec![dpi],
    });
    let second = Setting::Stages(Stages {
        active: 0,
        values: vec![Dpi { x: 1600, y: 1600 }],
    });
    let temp = Setting::Dpi(dpi);
    let plan = setting_changes(
        &[first.clone(), temp.clone()],
        &[temp.clone(), second.clone()],
        false,
    )
    .unwrap();
    assert_eq!(plan, [(first, second), (temp.clone(), temp)]);
}

#[test]
fn offline_edits_reject_stale_documents_and_hardware_commands() {
    let mut device = Device {
        mouse: None,
        state: Default::default(),
        lamps: Default::default(),
        switching: Default::default(),
    };
    assert!(
        device
            .edit(1, Edit::Automatic(Some(1)))
            .unwrap_err()
            .to_string()
            .contains("已更新")
    );
    assert!(
        device
            .edit(0, Edit::SelectSlot(1))
            .unwrap_err()
            .to_string()
            .contains("未连接")
    );
    assert!(device.edit(0, Edit::Automatic(Some(1))).is_err());
    assert_eq!(device.state.library.revision, 0);
}
