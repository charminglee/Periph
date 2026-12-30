use std::cell::Cell;

use super::*;

#[test]
fn local_triggers_keep_slot_and_button_distinct_from_media_and_profile_keys() {
    assert_eq!(local_key(PROFILE_USAGE), Some(LocalKey::Profile));
    assert_eq!(local_key(0), Some(LocalKey::Released));
    assert_eq!(local_key(0xE9), None);
    assert!(encode(1, Button::Left, Action::MacroTrigger).is_err());
    assert!(encode(0, Button::Back, Action::MacroTrigger).is_err());
    for slot in 1..=6 {
        for key in Button::ALL.into_iter().filter(|&b| b != Button::Left) {
            let mut data = encode(slot, key, Action::MacroTrigger).unwrap();
            assert_eq!(&data[3..5], &[10, 2]);
            assert_eq!(decode(&data), Action::MacroTrigger);
            let usage = u16::from_be_bytes([data[5], data[6]]);
            assert_eq!(local_key(usage), Some(LocalKey::Macro(slot, key)));
            data[0] = slot % 6 + 1;
            assert_eq!(decode(&data), Action::Unknown);
            data[0] = slot;
            data[1] = input(Button::Left);
            assert_eq!(decode(&data), Action::Unknown);
        }
    }
}

fn apply_changes(
    changes: &[(Button, Report, Report)],
    down: impl Fn(VIRTUAL_KEY) -> bool,
    write: impl FnMut(Button, &Report) -> Result<()>,
) -> Result<()> {
    let current = changes.iter().map(|(b, old, _)| (*b, decode(old))).collect();

    let target = changes.iter().map(|(b, _, new)| (*b, decode(new))).collect();

    apply_mappings(&current, &target, changes.to_vec(), down, || false, write)
}

#[test]
fn moving_right_click_between_buttons_never_gives_it_two_owners() {
    let right = Button::Right;
    let forward = Button::Forward;
    let game = Bindings::from([
        (right, Action::Keyboard(Shortcut::parse("Esc").unwrap())),
        (forward, right.standard()),
    ]);
    let desktop = Bindings::from([(right, right.standard()), (forward, forward.standard())]);

    for (from, to) in [(&game, &desktop), (&desktop, &game)] {
        let changes = [right, forward].map(|b| (b, encode(1, b, from[&b]).unwrap(), encode(1, b, to[&b]).unwrap()));
        let mut board = from.clone();
        apply_changes(
            &changes,
            |_| false,
            |button, report| {
                board.insert(button, decode(report));
                assert!(board.values().filter(|&&a| a == right.standard()).count() <= 1);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(&board, to);
    }
}

#[test]
fn a_held_right_click_on_the_new_owner_blocks_restoring_the_old_owner() {
    let right = Button::Right;
    let forward = Button::Forward;
    let back = Button::Back;
    let esc = Action::Keyboard(Shortcut::parse("Esc").unwrap());
    let changes = [
        (forward, right.standard(), forward.standard()),
        (right, esc, right.standard()),
        (back, Action::Disabled, back.standard()),
    ]
    .map(|(b, old, new)| (b, encode(1, b, old).unwrap(), encode(1, b, new).unwrap()));
    let pressed = Cell::new(false);
    let mut writes = Vec::new();
    let err = apply_changes(
        &changes,
        |vk| pressed.get() && vk == VK_RBUTTON,
        |button, report| {
            writes.push((button, decode(report)));
            pressed.set(button == right);
            Ok(())
        },
    )
    .unwrap_err();
    assert!(err.is::<HeldButton>());
    assert_eq!(writes, [(forward, forward.standard()), (right, right.standard())]);
}

#[test]
fn right_button_uses_the_current_output_until_release() {
    let right = Button::Right;
    let esc = encode(1, right, Action::Keyboard(Shortcut::parse("Esc").unwrap())).unwrap();
    let click = encode(1, right, right.standard()).unwrap();

    for (old, new, key) in [(esc, click, VK_ESCAPE), (click, esc, VK_RBUTTON)] {
        let changes = [(right, old, new)];
        let mut writes = Vec::new();
        let mut write = |button, report: &Report| {
            writes.push((button, *report));
            Ok(())
        };
        for _ in 0..3 {
            let err = apply_changes(&changes, |vk| vk == key, &mut write).unwrap_err();
            assert!(err.is::<HeldButton>());
        }
        apply_changes(&changes, |vk| vk == VK_LBUTTON, write).unwrap();
        assert_eq!(writes, [(right, new)]);
    }
}

#[test]
fn late_press_restores_only_previously_written_buttons() {
    let right = Button::Right;
    let back = Button::Back;
    let click = encode(1, right, right.standard()).unwrap();
    let forward = encode(1, right, Action::Mouse(Button::Forward)).unwrap();
    let esc = encode(1, back, Action::Keyboard(Shortcut::parse("Esc").unwrap())).unwrap();
    let changes = [
        (right, click, forward),
        (back, esc, encode(1, back, back.standard()).unwrap()),
    ];
    let pressed = Cell::new(false);
    let mut writes = Vec::new();

    let err = apply_changes(
        &changes,
        |vk| pressed.get() && vk == VK_ESCAPE,
        |button, report| {
            writes.push((button, *report));
            pressed.set(true);
            Ok(())
        },
    )
    .unwrap_err();
    assert!(err.is::<HeldButton>());
    assert_eq!(writes, [(right, forward), (right, click)]);
}

#[test]
fn a_press_during_the_last_write_restores_the_mapping_that_sent_it() {

    let right = Button::Right;

    let esc = encode(1, right, Action::Keyboard(Shortcut::parse("Esc").unwrap())).unwrap();

    let click = encode(1, right, right.standard()).unwrap();

    for (old, new, key) in [(esc, click, VK_ESCAPE), (click, esc, VK_RBUTTON)] {

        let pressed = Cell::new(false);

        let mut writes = Vec::new();

        let err = apply_changes(
            &[(right, old, new)],
            |vk| pressed.get() && vk == key,
            |_, report| {

                writes.push(*report);

                pressed.set(true);

                Ok(())
            },
        )
        .unwrap_err();

        assert!(err.is::<HeldButton>());

        assert_eq!(writes, [new, old]);
    }
}

#[test]

fn a_press_on_the_new_mapping_defers_other_writes_and_never_overwrites_the_held_output() {
    let right = Button::Right;
    let back = Button::Back;
    let esc = encode(1, right, Action::Keyboard(Shortcut::parse("Esc").unwrap())).unwrap();
    let changes = [
        (right, encode(1, right, right.standard()).unwrap(), esc),
        (
            back,
            encode(1, back, back.standard()).unwrap(),
            encode(1, back, Action::Disabled).unwrap(),
        ),
    ];

    let pressed = Cell::new(false);
    let mut writes = Vec::new();

    let err = apply_changes(
        &changes,
        |vk| pressed.get() && vk == VK_ESCAPE,
        |button, report| {
            writes.push((button, *report));
            pressed.set(true);
            Ok(())
        },
    )
    .unwrap_err();

    assert!(err.is::<HeldButton>());

    assert_eq!(writes, [(right, esc)]);
}

#[test]

fn a_held_destination_blocks_the_first_write() {

    let right = Button::Right;

    let esc = encode(1, right, Action::Keyboard(Shortcut::parse("Esc").unwrap())).unwrap();

    let click = encode(1, right, right.standard()).unwrap();

    let err = apply_changes(&[(right, click, esc)], |vk| vk == VK_ESCAPE, |_, _| panic!()).unwrap_err();

    assert!(err.is::<HeldButton>());
}

#[test]

fn unchanged_right_button_can_block_a_side_button_change() {
    let esc = Action::Keyboard(Shortcut::parse("Esc").unwrap());

    let back = Button::Back;

    let old = encode(1, back, back.standard()).unwrap();

    let new = encode(1, back, Action::Disabled).unwrap();

    let current = Bindings::from([(Button::Right, esc), (back, back.standard())]);

    let target = Bindings::from([(back, Action::Disabled)]);

    let err = apply_mappings(
        &current,
        &target,
        vec![(back, old, new)],
        |vk| vk == VK_ESCAPE,
        || false,
        |_, _| panic!(),
    )
    .unwrap_err();

    assert!(matches!(
        err.downcast_ref::<HeldButton>(),
        Some(HeldButton(Button::Right))
    ));
}

#[test]

fn a_short_click_while_reading_the_board_defers_the_write_even_after_key_up() {
    let right = Button::Right;

    let esc = Action::Keyboard(Shortcut::parse("Esc").unwrap());

    let old = encode(1, right, right.standard()).unwrap();

    let new = encode(1, right, esc).unwrap();

    let err = apply_mappings(
        &Bindings::from([(right, right.standard())]),
        &Bindings::from([(right, esc)]),
        vec![(right, old, new)],
        |_| false,
        || true,
        |_, _| panic!(),
    )
    .unwrap_err();

    assert!(err.is::<HeldButton>());
}

#[test]

fn a_burst_of_clicks_pauses_the_batch_until_the_receiver_is_quiet() {
    let right = Button::Right;

    let back = Button::Back;

    let esc = Action::Keyboard(Shortcut::parse("Esc").unwrap());

    let current = Bindings::from([(right, right.standard()), (back, back.standard())]);

    let target = Bindings::from([(right, esc), (back, Action::Disabled)]);

    let changes = [right, back].map(|b| (b, encode(1, b, current[&b]).unwrap(), encode(1, b, target[&b]).unwrap()));

    let busy = Cell::new(false);

    let mut writes = Vec::new();

    let err = apply_mappings(
        &current,
        &target,
        changes.to_vec(),
        |_| false,
        || busy.get(),
        |button, data| {

            writes.push((button, *data));

            busy.set(true);

            Ok(())
        },
    )
    .unwrap_err();

    assert!(err.is::<HeldButton>());

    assert_eq!(writes, [(right, changes[0].2)]);

    let partial = Bindings::from([(right, esc), (back, back.standard())]);

    apply_mappings(
        &partial,
        &target,
        changes[1..].to_vec(),
        |_| false,
        || false,
        |button, data| {

            writes.push((button, *data));

            Ok(())
        },
    )
    .unwrap();

    assert_eq!(writes, [(right, changes[0].2), (back, changes[1].2)]);
}

#[test]

fn a_press_during_rollback_preserves_the_output_until_release() {

    let right = Button::Right;

    let back = Button::Back;

    let click = encode(1, right, right.standard()).unwrap();

    let esc = encode(1, right, Action::Keyboard(Shortcut::parse("Esc").unwrap())).unwrap();

    let changes = [
        (right, click, esc),
        (
            back,
            encode(1, back, back.standard()).unwrap(),
            encode(1, back, Action::Disabled).unwrap(),
        ),
    ];

    let step = Cell::new(0);

    let mut writes = Vec::new();

    let err = apply_changes(
        &changes,
        |vk| matches!((step.get(), vk), (1, VK_XBUTTON1) | (2, VK_ESCAPE)),
        |button, data| {

            writes.push((button, *data));

            step.set(step.get() + 1);

            Ok(())
        },
    )
    .unwrap_err();

    assert!(err.is::<HeldButton>());

    assert_eq!(writes, [(right, esc), (right, click), (right, esc)]);
}

#[test]

fn failed_rollback_is_not_retried_as_a_held_button() {

    let right = Button::Right;

    let esc = encode(1, right, Action::Keyboard(Shortcut::parse("Esc").unwrap())).unwrap();

    let click = encode(1, right, right.standard()).unwrap();

    let pressed = Cell::new(false);

    let err = apply_changes(
        &[(right, esc, click)],
        |vk| pressed.get() && vk == VK_ESCAPE,
        |_, report| {

            ensure!(*report == click, "写回失败");

            pressed.set(true);
            Ok(())
        },
    )
    .unwrap_err();
    assert!(!err.is::<HeldButton>());
    assert!(err.to_string().contains("恢复按键映射失败"));
}

#[test]
fn keyboard_bindings_check_modifiers_and_key() {
    for (name, key) in [
        ("Win", VK_LWIN),
        ("RCtrl+M", VK_RCONTROL),
        ("RCtrl+M", VK_M),
        ("G", VK_G),
        ("H", VK_H),
        ("F24", VK_F24),
    ] {
        let action = Action::Keyboard(Shortcut::parse(name).unwrap());
        assert!(held(action, |vk| vk == key));
        assert!(!held(action, |vk| vk == VK_ESCAPE));
    }
}

#[test]
fn every_default_mapping_round_trips() {
    for button in Button::ALL {
        let action = button.standard();
        if button == Button::Left {
            assert!(encode(1, button, action).is_err());
        } else {
            assert_eq!(decode(&encode(1, button, action).unwrap()), action);
        }
    }
    assert_eq!(
        encode(2, Button::TiltLeft, Action::Mouse(Button::TiltRight)).unwrap(),
        [2, 52, 0, 1, 1, 105, 0, 0, 0, 0]
    );
    assert_eq!(
        encode(1, Button::Clutch, Button::Clutch.standard()).unwrap(),
        [1, 15, 0, 6, 5, 5, 1, 144, 1, 144]
    );
}

#[test]
fn preserves_modifier_and_tilt_reports_from_the_receiver() {
    for (button, raw) in [
        (Button::Clutch, [1, 15, 0, 2, 2, 0, 227, 0, 0, 0]),
        (Button::TiltLeft, [1, 52, 0, 14, 3, 104, 0, 142, 0, 0]),
        (Button::TiltRight, [1, 53, 0, 14, 3, 105, 0, 20, 0, 0]),
    ] {
        assert_eq!(encode(1, button, decode(&raw)).unwrap(), raw);
    }
}

#[test]
fn local_cycle_uses_consumer_control_and_recognizes_legacy_bindings() {
    let raw = encode(1, Button::ScrollMode, Action::CycleLocalBack).unwrap();
    assert_eq!(raw, [1, 106, 0, 10, 2, 3, 255, 0, 0, 0]);
    assert_eq!(
        decode(&[1, 106, 0, 17, 1, 84, 0, 0, 0, 0]),
        Action::CycleLocalBack
    );
    assert_eq!(decode(&[1, 15, 0, 10, 2, 3, 255, 0, 0, 0]), Action::Unknown);
    assert_eq!(decode(&raw), Action::CycleLocalBack);
    assert_eq!(
        decode(&[1, 106, 0, 18, 1, 1, 0, 0, 0, 0]),
        Action::ScrollMode
    );
    assert_eq!(decode(&[1, 15, 0, 17, 1, 84, 0, 0, 0, 0]), Action::Unknown);
    assert_eq!(decode(&[1, 106, 0, 17, 1, 81, 0, 0, 0, 0]), Action::Unknown);
    assert!(encode(1, Button::Back, Action::CycleLocalBack).is_err());
}

#[test]
fn keyboard_and_macro_reports() {
    let action = Action::Keyboard(Shortcut::parse("Ctrl+Alt+Delete").unwrap());
    let raw = encode(1, Button::Back, action).unwrap();
    assert_eq!(raw, [1, 4, 0, 2, 2, 5, 76, 0, 0, 0]);
    assert_eq!(decode(&raw), action);
    for mode in [
        Playback::Once,
        Playback::Repeat(9),
        Playback::Hold,
        Playback::Toggle,
    ] {
        let action = Action::OnboardMacro(0xabcd, mode);
        let raw = encode(1, Button::Forward, action).unwrap();
        assert_eq!(raw[5..7], [0xab, 0xcd]);
        assert_eq!(decode(&raw), action);
    }
    assert_eq!(decode(&[1, 2, 0, 2, 2, 0, 0, 0, 0, 0]), Action::Unknown);
    assert!(list(&[5, 2, 3]).is_err());
    assert!(list(&[2, 1, 1]).is_err());
}
