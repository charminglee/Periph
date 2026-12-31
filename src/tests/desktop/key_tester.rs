use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_A, VK_LSHIFT, VK_RETURN, VK_RSHIFT};

use super::{ATK, FULL, KeyTester};

#[test]
fn layouts_fit_their_bounds_without_overlapping_or_duplicate_keys() {
    for (keys, count, width, height) in [(&FULL, 104, 90, 26), (&ATK, 68, 64, 20)] {
        let mut codes = BTreeSet::new();
        let mut occupied = BTreeSet::new();
        assert_eq!(keys.len(), count);
        for cap in keys.iter() {
            assert!(codes.insert(cap.vk), "{}", cap.name);
            assert_eq!(cap.vk == 0, cap.name == "FN");
            for x in cap.x..cap.x + cap.width {
                for y in cap.y..cap.y + cap.height {
                    assert!(x < width && y < height && occupied.insert((x, y)), "{}", cap.name);
                }
            }
        }
    }
    for compact in ATK.iter().filter(|key| key.vk != 0) {
        assert!(FULL.iter().any(|key| key.name == compact.name && key.vk == compact.vk));
    }
}

#[test]
fn held_keys_do_not_repeat_and_interrupt_releases_without_fabricating_events() {
    let mut tester = KeyTester::default();
    let now = Instant::now();
    tester.key(VK_A, false, now);
    tester.key(VK_LSHIFT, true, now);
    tester.key(VK_LSHIFT, true, now);
    tester.key(VK_RSHIFT, true, now);
    tester.key(VK_A, true, now);
    tester.key(VK_A, false, now);
    assert_eq!(tester.held, BTreeSet::from([VK_LSHIFT, VK_RSHIFT]));
    assert_eq!(tester.total, 3);
    assert_eq!(tester.log.len(), 4);
    assert_eq!(tester.log[0].name.as_ref(), "A");
    assert_eq!(tester.log[0].time.len(), 12);
    assert!(!tester.log[0].down);
    tester.interrupt();
    tester.key(VK_LSHIFT, false, now);
    assert!(tester.held.is_empty());
    assert_eq!(tester.tested.len(), 3);
    assert_eq!(tester.log.len(), 4);
    tester.key(VK_LSHIFT, true, now);
    assert_eq!(tester.total, 4);
}

#[test]
fn apm_counts_the_last_minute_of_presses_even_when_the_log_is_full() {
    let mut tester = KeyTester::default();
    let now = Instant::now();
    for _ in 0..60 {
        tester.key(VK_RETURN, true, now);
        tester.key(VK_RETURN, false, now);
    }
    tester.key(0x100 + VK_RETURN, true, now + Duration::from_secs(4));
    assert_eq!(tester.log.len(), 100);
    assert_eq!(tester.log[0].name.as_ref(), "NumEnter");
    assert_eq!(tester.log[1].name.as_ref(), "ENTER");
    let bins = tester.activity(now + Duration::from_secs(59));
    assert_eq!(bins[0], 60);
    assert_eq!(bins.iter().sum::<u32>(), 61);
    assert_eq!(tester.activity(now + Duration::from_secs(60)).iter().sum::<u32>(), 1);
    assert_eq!(tester.activity(now + Duration::from_secs(64)), [0; 30]);
    tester.key(VK_A, true, now + Duration::from_secs(64));
    assert_eq!(tester.recent.len(), 1);
}
