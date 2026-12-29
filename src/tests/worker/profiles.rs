use super::*;
use Foreground::{Process, StartMenu};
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

    let read = |_| Some("app.exe".into());

    assert!(switch.query_path(Process(1), start, read).is_some());

    assert!(switch.query_path(Process(1), at(50), read).is_none());

    assert!(switch.query_path(Process(2), at(50), read).is_some());

    switch.pending = true;

    assert!(switch.query_path(Process(2), at(99), read).is_none());

    assert!(switch.query_path(Process(2), at(100), read).is_some());

    switch.pending = false;

    assert!(switch.query_path(Process(2), at(599), read).is_none());

    assert!(switch.query_path(Process(2), at(600), read).is_some());

    switch.reset_program();

    assert!(switch.query_path(Process(2), at(610), read).is_some());
}

#[test]

fn failed_path_read_retries_on_the_next_tick_and_requires_two_successful_samples() {

    let lib = switching_library();

    let mut switch = Switching::default();

    let start = Instant::now();

    let at = |ms| start + Duration::from_millis(ms);

    let read = |_| Some("game.exe".into());

    assert!(switch.query_path(Process(7), start, |_| None).is_none());

    let first = switch.query_path(Process(7), at(50), read).unwrap();

    assert_eq!(switch.update(first, &lib), None);

    let second = switch.query_path(Process(7), at(100), read).unwrap();

    assert_eq!(switch.update(second, &lib), Some(2));

    assert!(switch.query_path(Process(7), at(599), |_| unreachable!()).is_none());

    assert!(switch.query_path(Process(7), at(600), read).is_some());
}

#[test]

fn failed_refresh_of_the_same_program_does_not_undo_manual_activation() {

    let mut device = offline_device();

    let lib = device.state.library.clone();

    let start = Instant::now();

    let at = |ms| start + Duration::from_millis(ms);

    let read = |_| Some("game.exe".into());

    let first = device.switching.query_path(Process(7), start, read).unwrap();

    assert_eq!(device.switching.update(first, &lib), None);

    device.finish_activation(1, Activation::Manual);

    let switch = &mut device.switching;

    assert!(switch.query_path(Process(7), at(500), |_| None).is_none());

    for ms in [550, 1050] {

        let path = switch.query_path(Process(7), at(ms), read).unwrap();

        assert_eq!(switch.update(path, &lib), None);
    }
}

#[test]
fn automatic_switch_interrupts_only_once_even_when_it_has_to_retry() {
    let lib = switching_library();
    let mut switch = Switching::default();
    let game = "game.exe";
    let automatic = Activation::Automatic(Process(7));
    assert_eq!(switch.update(game.into(), &lib), None);
    assert_eq!(switch.update(game.into(), &lib), Some(2));
    let mut count = 0;
    switch
        .release_for_switch(&automatic, || {
            count += 1;
            Ok(())
        })
        .unwrap();
    assert_eq!(count, 1);
    assert!(!switch.confirm_program(Process(7), Some(Process(7)), Some(game), true));
    assert_eq!(switch.update(game.into(), &lib), Some(2));
    switch.release_for_switch(&automatic, || unreachable!()).unwrap();
    assert_eq!(switch.update("desktop.exe".into(), &lib), None);
    assert_eq!(switch.update("desktop.exe".into(), &lib), None);
    assert_eq!(switch.update(game.into(), &lib), None);
    assert_eq!(switch.update(game.into(), &lib), Some(2));
    assert!(switch.release_for_switch(&automatic, || bail!("未能松开")).is_err());
    assert_eq!(switch.update(game.into(), &lib), Some(2));
    switch.release_for_switch(&automatic, || unreachable!()).unwrap();
}

#[test]
fn manual_switch_releases_keys_but_storing_a_profile_does_not() {
    let mut switch = Switching::default();
    switch
        .release_for_switch(&Activation::Store(2), || unreachable!())
        .unwrap();
    let mut count = 0;
    for _ in 0..2 {
        switch
            .release_for_switch(&Activation::Manual, || {
                count += 1;
                Ok(())
            })
            .unwrap();
    }
    assert_eq!(count, 2);
}

#[test]
fn foreground_must_be_stable_and_switches_only_once() {
    let lib = Library {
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
fn start_menu_overrides_the_same_game_window_only_while_visible() {
    let menu = StartMenu.path().unwrap();
    assert!(
        menu.ends_with(
            r"\SystemApps\Microsoft.Windows.StartMenuExperienceHost_cw5n1h2txyewy\StartMenuExperienceHost.exe"
        )
    );
    let mut lib = Library {
        manual: Some(2),
        profiles: vec![
            Profile {
                id: 1,
                name: "默认".into(),
                programs: vec![menu.clone()],
                preset: Preset::default(),
            },
            Profile {
                id: 2,
                name: "游戏".into(),
                programs: vec!["game.exe".into()],
                preset: Preset::default(),
            },
        ],
        ..Default::default()
    };
    let mut switch = Switching::default();
    let now = Instant::now();
    for (i, (visible, want)) in [
        (false, None),
        (false, Some(2)),
        (true, None),
        (true, Some(1)),
        (false, None),
        (false, Some(2)),
    ]
    .into_iter()
    .enumerate()
    {
        let target = Foreground::from_window(7, visible).unwrap();
        let at = now + Duration::from_millis(50 * i as u64);
        let read = |target| match target {
            StartMenu => Some(menu.clone()),
            Process(7) => Some(r"C:\Games\game.exe".into()),
            _ => unreachable!(),
        };
        let path = switch.query_path(target, at, read).unwrap();
        assert_eq!(switch.update(path, &lib), want);
    }

    assert_eq!(Foreground::from_window(0, true), Some(StartMenu));
    assert_eq!(Foreground::from_window(0, false), None);
    lib.profiles[0].programs.clear();
    assert_eq!(switch.update(menu.clone(), &lib), None);
    assert_eq!(switch.update(menu.clone(), &lib), None);

    assert!(!switch.confirm_program(StartMenu, Some(Process(7)), Some(&menu), false));
}

#[test]
fn stale_activation_is_cancelled_and_requires_fresh_samples() {
    let lib = Library {
        profiles: vec![Profile {
            id: 2,
            name: "游戏".into(),
            programs: vec!["game.exe".into()],
            preset: Preset::default(),
        }],
        ..Default::default()
    };
    let game = r"C:\Games\game.exe";
    for (target, path) in [
        (Some(Process(42)), Some(game)),
        (Some(StartMenu), Some(game)),
        (None, Some(game)),
        (Some(Process(7)), None),
        (Some(Process(7)), Some(r"D:\Other\game.exe")),
    ] {
        let mut switch = Switching::default();
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        let read = |_| Some(game.into());
        let first = switch.query_path(Process(7), now, read).unwrap();
        assert_eq!(switch.update(first, &lib), None);
        let second = switch.query_path(Process(7), at(50), read).unwrap();
        assert_eq!(switch.update(second, &lib), Some(2));
        assert!(switch.confirm_program(Process(7), Some(Process(7)), Some(game), false));
        assert!(!switch.confirm_program(Process(7), target, path, false));
        let fresh = switch.query_path(Process(7), at(60), read).unwrap();
        assert_eq!(switch.update(fresh, &lib), None);
        assert_eq!(switch.update(game.into(), &lib), Some(2));
    }
}

fn switching_library() -> Library {

    let preset = Preset {
        settings: vec![Setting::Brightness(40)],
        ..Default::default()
    };

    Library {
        revision: 2,
        manual: Some(1),
        profiles: vec![
            Profile {
                id:       1,
                name:     "默认".into(),
                programs: vec![],
                preset:   preset.clone(),
            },
            Profile {
                id: 2,
                name: "游戏".into(),
                programs: vec!["game.exe".into()],
                preset,
            },
        ],
        ..Default::default()
    }
}

fn offline_device() -> Device {

    Device {
        mouse:     None,
        state:     device_core::Snapshot {
            library: Arc::new(switching_library()),
            ..Default::default()
        },
        lamps:     Default::default(),
        switching: Default::default(),
    }
}

#[test]

fn manual_activation_overrides_pending_switch_until_the_foreground_changes() {

    let mut device = offline_device();

    let lib = device.state.library.clone();

    let game = "game.exe";

    assert_eq!(device.switching.update(game.into(), &lib), None);

    device.finish_activation(1, Activation::Manual);

    assert_eq!(device.state.current_profile, Some(1));

    assert_eq!(device.switching.update(game.into(), &lib), None);

    assert_eq!(device.switching.update(game.into(), &lib), None);

    assert_eq!(device.switching.update("desktop.exe".into(), &lib), None);

    assert_eq!(device.switching.update(game.into(), &lib), None);

    assert_eq!(device.switching.update(game.into(), &lib), Some(2));

    assert!(
        !device
            .switching
            .confirm_program(Process(7), Some(Process(7)), Some(game), true)
    );

    device.finish_activation(1, Activation::Manual);

    assert_eq!(device.switching.update(game.into(), &lib), None);
}

#[test]

fn failed_manual_activation_keeps_the_pending_switch() {

    let mut device = offline_device();

    let lib = device.state.library.clone();

    assert_eq!(device.switching.update("game.exe".into(), &lib), None);

    let error = device.edit(lib.revision, Edit::Activate(1)).unwrap_err();

    assert!(error.to_string().contains("鼠标未连接"));

    assert_eq!(device.switching.update("game.exe".into(), &lib), Some(2));
}

#[test]
fn saved_programs_work_regardless_of_the_legacy_slot_setting() {
    let library = switching_library();
    let mut saved = serde_json::to_value(&library).unwrap();
    for slot in [None, Some(1), Some(4)] {
        saved["automatic_slot"] = serde_json::json!(slot);
        let loaded: Library = serde_json::from_value(saved.clone()).unwrap();
        loaded.validate().unwrap();
        assert_eq!(loaded, library);
        assert!(loaded.has_programs());
        assert_eq!(loaded.for_program("game.exe"), Some(2));
        assert!(serde_json::to_value(&loaded).unwrap().get("automatic_slot").is_none());
    }
}

#[test]
fn deferred_switch_follows_the_latest_foreground() {
    let lib = Library {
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

fn receiver_input_during_activation_rechecks_the_foreground_after_release() {

    let lib = Library {
        profiles: vec![Profile {
            id:       2,
            name:     "游戏".into(),
            programs: vec!["game.exe".into()],
            preset:   Preset::default(),
        }],
        ..Default::default()
    };

    let mut switch = Switching::default();

    let game = "game.exe";

    assert_eq!(switch.update(game.into(), &lib), None);

    assert_eq!(switch.update(game.into(), &lib), Some(2));

    assert!(!switch.confirm_program(Process(7), Some(Process(7)), Some(game), true));

    assert_eq!(switch.update(game.into(), &lib), Some(2));

    assert!(!switch.confirm_program(Process(7), Some(Process(7)), Some(game), true));

    assert_eq!(switch.update("desktop.exe".into(), &lib), None);

    assert_eq!(switch.update("desktop.exe".into(), &lib), None);

    assert!(!switch.pending);
}

#[test]

fn interrupted_mapping_prefers_the_new_foreground_and_recovers_only_a_known_profile() {
    let mut lib = Library {
        profiles: vec![
            Profile {
                id:       1,
                name:     "原配置".into(),
                programs: vec![],
                preset:   Preset::default(),
            },
            Profile {
                id:       2,
                name:     "游戏".into(),
                programs: vec!["game.exe".into()],
                preset:   Preset::default(),
            },
        ],
        ..Default::default()
    };

    let mut switch = Switching {
        interrupted_profile: Some(1),
        ..Default::default()
    };

    assert_eq!(switch.update("game.exe".into(), &lib), None);

    assert_eq!(switch.update("game.exe".into(), &lib), Some(2));

    assert_eq!(switch.update("unmatched.exe".into(), &lib), None);

    assert_eq!(switch.update("unmatched.exe".into(), &lib), Some(1));
    switch
        .release_for_switch(&Activation::Automatic(Process(8)), || unreachable!())
        .unwrap();

    assert_eq!(switch.update("unmatched.exe".into(), &lib), None);

    lib.profiles.remove(0);

    switch.pending = true;

    assert_eq!(switch.update("unmatched.exe".into(), &lib), None);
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
            .edit(1, Edit::SelectSlot(1))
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
    assert!(device.edit(0, Edit::RemoveSlot(3)).is_err());
    assert_eq!(device.state.library.revision, 0);
}
