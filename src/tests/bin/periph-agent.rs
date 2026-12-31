use super::*;

#[test]
fn tray_menu_clears_the_taskbar_and_stays_near_an_overflow_icon() {
    let monitor = MonitorMetrics {
        monitor_area: ScreenRect::from_origin((-1920, 0), (1920, 1080)),
        work_area:    ScreenRect::from_origin((-1920, 0), (1920, 1008)),
        dpi:          144,
    };
    let above = TPM_CENTERALIGN | TPM_BOTTOMALIGN;
    let icon = ScreenRect::from_origin((-284, 1020), (48, 48));
    assert_eq!(tray_menu_position(icon, monitor), (-260, 999, above));
    let overflow = ScreenRect::from_origin((-420, 860), (48, 48));
    assert_eq!(tray_menu_position(overflow, monitor), (-396, 851, above));
}

#[test]
fn tray_menu_opens_inward_on_top_and_side_taskbars() {
    let monitor_area = ScreenRect::from_origin((0, 0), (1920, 1080));
    let position = |origin, work_area| {
        let monitor = MonitorMetrics {
            monitor_area,
            work_area,
            dpi: 96,
        };
        tray_menu_position(ScreenRect::from_origin(origin, (32, 32)), monitor)
    };
    assert_eq!(
        position((1640, 8), ScreenRect::from_origin((0, 48), (1920, 1032))),
        (1656, 54, TPM_CENTERALIGN | TPM_TOPALIGN)
    );
    assert_eq!(
        position((8, 900), ScreenRect::from_origin((48, 0), (1872, 1080))),
        (54, 916, TPM_LEFTALIGN | TPM_VCENTERALIGN)
    );
    assert_eq!(
        position((1880, 900), ScreenRect::from_origin((0, 0), (1872, 1080))),
        (1866, 916, TPM_RIGHTALIGN | TPM_VCENTERALIGN)
    );
}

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
fn lowest_battery_prefers_minimum_known_and_discharging_device() {
    let dev = |level, charging, low_alert| TrayBattery {
        level,
        charging,
        low_alert,
    };
    assert_eq!(lowest_battery(&[]), TrayBattery::default());
    assert_eq!(
        lowest_battery(&[dev(None, false, 20), dev(None, true, 20)]),
        dev(None, false, 20)
    );
    assert_eq!(
        lowest_battery(&[dev(None, false, 20), dev(Some(82), false, 20), dev(Some(18), false, 20)]),
        dev(Some(18), false, 20)
    );
    assert_eq!(
        lowest_battery(&[dev(Some(20), true, 20), dev(Some(20), false, 20)]),
        dev(Some(20), false, 20)
    );
    assert_eq!(
        lowest_battery(&[dev(Some(15), false, 10), dev(Some(15), false, 20)]),
        dev(Some(15), false, 20)
    );
}

#[test]
fn battery_icon_keeps_unknown_empty_low_normal_full_and_charging_distinct() {
    let at = |image: &[u8], size: usize, x: usize, y: usize| {
        assert_eq!(image.len(), size * size * 4);
        let i = (y * size + x) * 4;
        [image[i], image[i + 1], image[i + 2], image[i + 3]]
    };
    let dev = |level, charging| TrayBattery {
        level,
        charging,
        low_alert: 20,
    };

    let unknown16 = render_icon(dev(None, false), 16, false);
    assert!(at(&unknown16, 16, 4, 6)[3] > 120);
    assert_eq!(at(&unknown16, 16, 8, 6), [0; 4]);
    assert_eq!(at(&unknown16, 16, 8, 14), [255, 255, 255, 66]);
    assert!(at(&unknown16, 16, 0, 13)[3] < at(&unknown16, 16, 8, 14)[3]);

    let empty16 = render_icon(dev(Some(0), false), 16, false);
    assert_eq!(at(&empty16, 16, 8, 14), [255, 255, 255, 66]);
    assert_ne!(empty16, unknown16);

    let low_dark = render_icon(dev(Some(15), false), 16, false);
    assert_eq!(at(&low_dark, 16, 1, 14), [250, 204, 21, 255]);
    assert_eq!(at(&low_dark, 16, 13, 14), [255, 255, 255, 66]);
    assert!(at(&low_dark, 16, 0, 13)[3] < 200);
    let low_light = render_icon(dev(Some(15), false), 16, true);
    assert_eq!(at(&low_light, 16, 1, 14), [202, 138, 4, 255]);

    let normal16 = render_icon(dev(Some(41), false), 16, false);
    assert_eq!(at(&normal16, 16, 2, 14), [52, 211, 153, 255]);
    assert_eq!(at(&normal16, 16, 13, 14), [255, 255, 255, 66]);

    let full32 = render_icon(dev(Some(100), false), 32, false);
    assert_eq!(at(&full32, 32, 28, 29), [52, 211, 153, 255]);
    assert!(at(&full32, 32, 1, 27)[3] < 220);

    let charging16 = render_icon(dev(Some(41), true), 16, false);
    assert_eq!(at(&charging16, 16, 2, 14), [56, 189, 248, 255]);
    let has_bolt = (0..12)
        .flat_map(|y| (10..16).map(move |x| (x, y)))
        .any(|(x, y)| at(&charging16, 16, x, y)[..3] == [125, 211, 252]);
    assert!(has_bolt);
}
