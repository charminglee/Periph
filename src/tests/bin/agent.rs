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
