use super::*;
#[test]
fn random_tide_moves_continuously_and_preserves_the_fixed_pair() {
    let mut zone = Zone {
        effect: Effect::Tide,
        random: true,
        second: Some(0x0000ff),
        ..Default::default()
    };
    let color = |z: &Zone, time| z.pixel(0, time, 0., 0.);
    let half_cycle = 0.5 / (0.10 + 3. * 0.065);
    let boundary = half_cycle / 2.;
    let before = color(&zone, boundary - 0.001);
    let after = color(&zone, boundary + 0.001);
    assert_eq!(before, after);
    assert_ne!(after, color(&zone, boundary + half_cycle));
    zone.random = false;
    assert_eq!(color(&zone, boundary), [0, 0, 255]);
}

#[test]
fn independent_zones() {
    let mut lights = Lighting::default();
    lights.zones[4].effect = Effect::Reactive;
    let a = lights.frame(1., 0., 0.);
    let b = lights.frame(2., 3., 0.);
    assert_eq!(a[4], [53, 214, 160]);
    assert_eq!(b[4], [0; 3]);
    assert_eq!(a[5], b[5]);
    lights.zones[5].brightness = 101;
    assert!(lights.validate().is_err())
}
