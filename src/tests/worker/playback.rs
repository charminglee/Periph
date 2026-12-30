use super::*;

#[test]
fn hold_stops_on_release_and_toggle_stops_on_the_next_distinct_press() {
    for playback in [Playback::Hold, Playback::Toggle] {
        let mut player = Player::default();
        let m = Macro {
            id: 1,
            name: "长按".into(),
            playback,
            sequence: "+Ctrl 65535ms -Ctrl".into(),
        };
        let (tx, rx) = mpsc::channel();
        player.press(Button::Back, &m, move |step| Ok(tx.send(step)?)).unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            Step::Down(Input::Key(0xE0))
        );
        player.press(Button::Back, &m, |_| unreachable!()).unwrap();
        player.release().unwrap();
        if playback == Playback::Toggle {
            assert!(player.running.is_some());
            assert!(rx.try_recv().is_err());
            player.press(Button::Back, &m, |_| unreachable!()).unwrap();
        }
        assert!(player.running.is_none());
        assert_eq!(rx.try_recv().unwrap(), Step::Up(Input::Key(0xE0)));
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn finite_modes_keep_key_order_and_exact_waits() {
    let steps = parse_sequence("Ctrl+C 150ms M4 WheelDown").unwrap();
    for (mode, count) in [(Playback::Once, 1), (Playback::Repeat(3), 3)] {
        let mut sent = Vec::new();
        let mut waits = Vec::new();
        play(
            &steps,
            mode,
            |ms| {
                if ms > 0 {
                    waits.push(ms);
                }
                false
            },
            |step| {
                sent.push(step);
                Ok(())
            },
        )
        .unwrap();
        let events: Vec<_> = steps.iter().copied().filter(|s| !matches!(s, Step::Wait(_))).collect();
        assert_eq!(sent, events.repeat(count));
        assert_eq!(waits, [20, 150, 20].repeat(count));
    }
}

#[test]
fn cancellation_releases_only_held_keys_in_reverse_order() {
    let steps = parse_sequence("+Ctrl +M1 65535ms -M1 -Ctrl A").unwrap();
    for mode in [Playback::Once, Playback::Repeat(2), Playback::Hold, Playback::Toggle] {
        let mut sent = Vec::new();
        play(
            &steps,
            mode,
            |ms| ms == 65535,
            |step| {
                sent.push(step);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(sent, [steps[0], steps[1], steps[3], steps[4]]);
    }
}

#[test]
fn interrupted_output_still_attempts_every_release() {
    let steps = parse_sequence("Ctrl+C").unwrap();
    let mut sent = Vec::new();
    let result = play(
        &steps,
        Playback::Once,
        |_| false,
        |step| {
            sent.push(step);
            ensure!(!matches!(step, Step::Up(_)), "拒绝输入");
            Ok(())
        },
    );
    assert!(result.is_err());
    assert_eq!(sent, [steps[0], steps[1], steps[3], steps[3], steps[4]]);
}

#[test]
fn wheel_only_loops_yield_and_can_be_stopped() {
    for mode in [Playback::Hold, Playback::Toggle] {
        let mut count = 0;
        play(
            &[Step::Wheel(1)],
            mode,
            |ms| ms > 0,
            |_| {
                count += 1;
                assert!(count <= 1);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(count, 1);
    }
}
