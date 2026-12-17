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
fn foreground_changes_and_retries_use_the_fast_interval() {
    let mut switch = Switching::default();
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    assert!(switch.begin_query(1, start));
    assert!(!switch.begin_query(1, at(50)));
    assert!(switch.begin_query(2, at(50)));
    switch.pending = true;
    assert!(!switch.begin_query(2, at(99)));
    assert!(switch.begin_query(2, at(100)));
    switch.pending = false;
    assert!(!switch.begin_query(2, at(599)));
    assert!(switch.begin_query(2, at(600)));
    switch.reset_program();
    assert!(switch.begin_query(2, at(610)));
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
        ("calc.exe", None),
        ("edit.exe", None),
        ("edit.exe", Some(2)),
    ] {
        assert_eq!(switch.update(app.into(), &lib), want);
    }
}

#[test]
fn stale_activation_is_cancelled_and_requires_fresh_samples() {
    let lib = Library {
        automatic_slot: Some(1),
        profiles: vec![Profile {
            id: 2,
            name: "游戏".into(),
            programs: vec!["game.exe".into()],
            preset: Preset::default(),
        }],
        ..Default::default()
    };
    let game = r"C:\Games\game.exe";
    for (pid, path) in [
        (Some(42), Some(game)),
        (None, Some(game)),
        (Some(7), None),
        (Some(7), Some(r"D:\Other\game.exe")),
    ] {
        let mut switch = Switching::default();
        let now = Instant::now();
        assert!(switch.begin_query(7, now));
        assert_eq!(switch.update(game.into(), &lib), None);
        assert!(switch.begin_query(7, now + Duration::from_millis(50)));
        assert_eq!(switch.update(game.into(), &lib), Some(2));
        assert!(switch.confirm_program(7, Some(7), Some(game)));
        assert!(!switch.confirm_program(7, pid, path));
        assert!(switch.begin_query(7, now + Duration::from_millis(60)));
        assert_eq!(switch.update(game.into(), &lib), None);
        assert_eq!(switch.update(game.into(), &lib), Some(2));
    }
}

#[test]
fn deferred_switch_follows_the_latest_foreground() {
    let lib = Library {
        automatic_slot: Some(1),
        manual: Some(1),
        profiles: vec![Profile {
            id: 2,
            name: "游戏".into(),
            programs: vec!["game.exe".into()],
            preset: Preset::default(),
        }],
        ..Default::default()
    };
    let mut switch = Switching::default();
    assert_eq!(switch.update("game.exe".into(), &lib), None);
    assert_eq!(switch.update("game.exe".into(), &lib), Some(2));
    switch.pending = true;
    assert_eq!(switch.update("game.exe".into(), &lib), Some(2));
    switch.pending = true;
    assert_eq!(switch.update("desktop.exe".into(), &lib), None);
    assert_eq!(switch.update("desktop.exe".into(), &lib), None);
    assert!(!switch.pending);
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
