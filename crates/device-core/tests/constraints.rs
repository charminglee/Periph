use device_core::{
    DisabledStage, Dpi, Preferences, StageEdit, Stages,
    lighting::{Effect, Lighting},
};

#[test]
fn dpi_stage_bounds() {
    let dpi = Dpi { x: 100, y: 35000 };
    assert!(dpi.validate().is_ok());
    assert!(Dpi { x: 99, ..dpi }.validate().is_err());
    assert!(Dpi { y: 35001, ..dpi }.validate().is_err());
    for count in 0..=6 {
        let mut stages = Stages {
            active: 0,
            values: vec![dpi; count],
        };
        assert_eq!(stages.validate().is_ok(), (1..=5).contains(&count));
        stages.active = count;
        assert!(stages.validate().is_err());
    }
}

#[test]
fn valid_preferences_keep_off_distinct_from_zero_brightness() {
    let mut prefs = Preferences {
        low_alert: 0,
        lights_idle: 0,
        ..Default::default()
    };
    assert!(prefs.validate().is_ok());
    prefs.last_brightness = 0;
    assert!(prefs.validate().is_err());
    prefs.last_brightness = 100;
    prefs.lights_idle = 16;
    assert!(prefs.validate().is_err());
    prefs.lights_idle = 15;
    prefs.low_alert = 101;
    assert!(prefs.validate().is_err());
    prefs.low_alert = 20;
    prefs.disabled_stages = vec![
        DisabledStage {
            slot: 0,
            dpi: Dpi { x: 550, y: 550 }
        };
        5
    ];
    assert!(prefs.validate().is_err());
}

#[test]
fn mixed_lighting_never_replaces_the_device_preset() {
    let mut l = Lighting::default();
    assert!(l.native() && !l.dynamic());
    l.zones[11].brightness = 0;
    assert!(!l.native() && !l.dynamic());
    let image = l.frame(0., 0., 0.);
    assert_eq!(image[11], [0; 3]);
    assert_eq!(image[10], [53, 214, 160]);
    l.zones[0].effect = Effect::Audio;
    assert!(!l.native() && l.dynamic());
    assert_eq!(l.frame(0., 0., 0.)[0], [0; 3]);
    assert_ne!(l.frame(0., 0., 1.)[0], [0; 3]);
    l.zones[0].speed = 0;
    assert!(l.validate().is_err());
    l.zones[0].speed = 5;
    l.zones[0].second = Some(0x1ffffff);
    assert!(l.validate().is_err());
}

#[test]
fn dynamic_presets_animate_and_honor_direction() {
    for effect in [
        Effect::Breathing,
        Effect::Wave,
        Effect::Tide,
        Effect::Fire,
        Effect::Starlight,
        Effect::Spectrum,
    ] {
        let mut lights = Lighting::default();
        for z in &mut lights.zones {
            z.effect = effect
        }
        assert!(lights.dynamic());
        assert_eq!(lights.native(), effect == Effect::Spectrum);
        let start = lights.frame(0., 0., 0.);
        assert!((1..30).any(|t| lights.frame(t as f32 / 10., 0., 0.) != start));
        if matches!(effect, Effect::Wave | Effect::Tide) {
            for z in &mut lights.zones {
                z.reverse = true
            }
            let backwards = lights.frame(0., 0., 0.);
            assert_eq!(backwards[1], start[10]);
            assert_ne!(backwards[1], start[1]);
        }
    }
}

#[test]
fn disabled_stages_return_to_their_original_slots() {
    let mut paused = Vec::new();
    let original = Stages {
        active: 1,
        values: [400, 550, 1000, 1200, 2000]
            .map(|x| Dpi { x, y: x })
            .to_vec(),
    };
    let mut stages = original.clone();
    for _ in 0..4 {
        stages = stages.edited(StageEdit::Disable, &mut paused).unwrap();
    }
    assert!(stages.edited(StageEdit::Disable, &mut paused).is_err());
    assert!(
        stages
            .edited(StageEdit::Add(Dpi { x: 100, y: 100 }), &mut paused)
            .is_err()
    );
    for index in [2, 0, 1, 0] {
        stages = stages
            .edited(StageEdit::Enable(index), &mut paused)
            .unwrap();
    }
    assert_eq!(stages.values, original.values);
    assert!(paused.is_empty());
    assert_eq!(stages.active, 0);
    stages = stages.edited(StageEdit::Select(1), &mut paused).unwrap();
    let old = stages.values[1];
    stages = stages
        .edited(StageEdit::Update(3, Dpi { x: 1200, y: 1201 }), &mut paused)
        .unwrap();
    assert_eq!(stages.values[1], old);
    assert_eq!(stages.values[3].y, 1201);
}

#[test]
fn disabling_by_enabled_index_keeps_the_active_slot_even_with_equal_dpi() {
    let original = Stages {
        active: 2,
        values: [400, 800, 800, 1600, 3200].map(|x| Dpi { x, y: x }).to_vec(),
    };
    let mut paused = Vec::new();
    let mut stages = original.edited(StageEdit::DisableAt(0), &mut paused).unwrap();
    assert_eq!(stages.active, 1);
    stages = stages.edited(StageEdit::DisableAt(2), &mut paused).unwrap();
    assert_eq!(stages.active, 1);
    assert_eq!((paused[1].slot, paused[1].dpi), (3, original.values[3]));
    assert!(stages.edited(StageEdit::DisableAt(3), &mut paused).is_err());
    for _ in 0..2 {
        stages = stages.edited(StageEdit::Enable(0), &mut paused).unwrap();
    }
    assert_eq!(stages, original);

    for active in [2, 2, 1, 0] {
        stages = stages.edited(StageEdit::DisableAt(stages.active), &mut paused).unwrap();
        assert_eq!(stages.active, active);
    }
    assert!(stages.edited(StageEdit::DisableAt(0), &mut paused).is_err());
    assert_eq!(paused.len(), 4);
}
