use std::time::{Duration, Instant};

use nyui::gpui::point;

use super::{BARS, RANGES, TRAIL_LIMIT, Trajectory};

#[test]
fn only_continuous_movement_contributes_to_intervals() {
    let mut t = Trajectory::default();
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    assert!(t.sample(point(0., 0.), start));
    assert!(!t.sample(point(0., 0.), at(1)));
    assert!(t.sample(point(0.1, 0.1), at(2)));
    assert!(t.sample(point(0.2, 0.2), at(6)));
    assert_eq!(t.intervals, 2);
    assert_eq!(t.mean, 3.);
    assert_eq!(t.m2, 2.);
    assert_eq!(t.latest, Some(4.));
    assert_eq!(t.maximum, 4.);
    t.interrupt();
    t.sample(point(0.3, 0.3), at(7));
    t.sample(point(0.4, 0.4), at(508));
    assert_eq!(t.intervals, 2);
    assert!(!t.trail[3].1 && !t.trail[4].1);
    t.sample(point(0.5, 0.5), at(1008));
    assert_eq!(t.intervals, 3);
    assert_eq!(t.maximum, 500.);
    assert!(t.trail[5].1);
}

#[test]
fn pause_and_clear_preserve_view_settings_without_reconnecting_points() {
    let mut t = Trajectory {
        range: 8,
        ..Default::default()
    };
    let start = Instant::now();
    t.sample(point(0., 0.), start);
    t.toggle_pause();
    assert!(!t.sample(point(0.1, 0.1), start + Duration::from_millis(2)));
    t.toggle_pause();
    t.sample(point(0.2, 0.2), start + Duration::from_millis(4));
    assert!(!t.trail[1].1);
    assert_eq!(t.intervals, 0);
    t.sample(point(0.3, 0.3), start + Duration::from_millis(6));
    t.toggle_pause();
    t.clear();
    assert!(t.paused && t.trail.is_empty());
    assert_eq!(t.range, 8);
    assert_eq!((t.samples, t.intervals, t.latest), (0, 0, None));
    assert_eq!(t.histogram(), [0; BARS + 1]);
}

#[test]
fn changing_range_rebins_all_intervals_including_overflow() {
    let mut t = Trajectory::default();
    let mut now = Instant::now();
    t.sample(point(0., 0.), now);
    for (i, us) in [125, 250, 8000, 16000, 32000, 64000, 150000].into_iter().enumerate() {
        now += Duration::from_micros(us);
        t.sample(point(0., (i + 1) as f32 / 10.), now);
    }
    for (range, overflow) in RANGES.into_iter().zip([5, 4, 3, 2]) {
        t.range = range;
        let bars = t.histogram();
        assert_eq!(bars[BARS], overflow);
        assert_eq!(bars.into_iter().sum::<u64>(), 7);
    }
    t.range = 8;
    assert_eq!(t.histogram()[..2], [1, 1]);
}

#[test]
fn trail_has_a_fixed_limit_while_totals_keep_growing() {
    let mut t = Trajectory::default();
    let start = Instant::now();
    for i in 0..=TRAIL_LIMIT {
        t.sample(point((i % 2) as f32, 0.), start + Duration::from_millis(i as u64));
    }
    assert_eq!(t.trail.len(), TRAIL_LIMIT);
    assert_eq!(t.samples, TRAIL_LIMIT as u64 + 1);
    assert_eq!(t.intervals, TRAIL_LIMIT as u64);
    assert_eq!(t.histogram()[2], TRAIL_LIMIT as u64);
}
