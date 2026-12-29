use super::*;
#[test]
fn once_per_cycle() {
    let mut a = Alerts::default();
    let mut s = Snapshot::default();
    s.values.charging = Some(false);
    for (level, alert) in [
        (None, false),
        (Some(20), true),
        (Some(15), false),
        (None, false),
        (Some(0), false),
        (Some(50), false),
        (Some(10), true),
    ] {
        s.values.battery = level;
        assert_eq!(a.check(&s).is_some(), alert);
    }
    s.values.charging = Some(true);
    s.values.battery = Some(100);
    assert!(a.check(&s).is_some());
    assert!(a.check(&s).is_none());
}
#[test]
fn unknown_charging_and_disabled_alerts_are_silent() {
    let mut a = Alerts::default();
    let mut s = Snapshot::default();
    s.values.battery = Some(0);
    assert!(a.check(&s).is_none());
    s.values.charging = Some(false);
    s.preferences.low_alert = 0;
    assert!(a.check(&s).is_none());
    s.preferences.low_alert = 5;
    assert!(a.check(&s).unwrap().contains("0%"));
    s.values.charging = Some(true);
    assert!(a.check(&s).is_none());
    s.values.battery = Some(100);
    s.preferences.full_alert = false;
    assert!(a.check(&s).is_none());
    s.values.battery = Some(99);
    s.preferences.full_alert = true;
    assert!(a.check(&s).is_none());
    s.values.battery = Some(100);
    assert!(a.check(&s).is_some());
    s.values.charging = None;
    assert!(a.check(&s).is_none());
    s.values.charging = Some(true);
    assert!(a.check(&s).is_none());
}

#[test]
fn battery_icon_keeps_unknown_empty_low_and_charging_distinct() {
    let mut state = Snapshot::default();
    state.preferences.low_alert = 20;
    let pixel = |state: &Snapshot| {
        let image = icon(state);
        assert_eq!(image.len(), 32 * 32 * 4);
        let i = (15 * 32 + 5) * 4;
        [image[i], image[i + 1], image[i + 2], image[i + 3]]
    };
    assert_eq!(pixel(&state), [160, 160, 160, 255]);
    state.values.battery = Some(0);
    assert_eq!(pixel(&state), [0; 4]);
    state.values.battery = Some(20);
    assert_eq!(pixel(&state), [255, 139, 69, 255]);
    state.values.battery = Some(50);
    assert_eq!(pixel(&state), [52, 218, 157, 255]);
    state.values.charging = Some(true);
    assert_eq!(pixel(&state), [64, 190, 255, 255]);
}
