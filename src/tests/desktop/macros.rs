use super::{Key, MAX_STEPS, Modifiers, MouseButton, Recording, parse_sequence, sequence_stats};

#[test]
fn summaries_use_expanded_steps_and_all_waits_for_one_playback() {
    assert_eq!(sequence_stats("Ctrl+C 150ms\nCtrl+V"), Ok((11, 190)));
    assert_eq!(sequence_stats("M1 65535ms WheelUp 65535ms"), Ok((6, 131090)));
    assert!(sequence_stats("+Ctrl").is_err());
    assert!(sequence_stats(&"WheelDown ".repeat(MAX_STEPS + 1)).is_err());
}

#[test]
fn discards_repeat_and_releases_held_inputs_when_recording_stops() {
    let mut r = Recording::default();
    r.modifiers(Modifiers {
        control: true,
        ..Default::default()
    });
    r.press(Key::Key(6), true);
    r.press(Key::Key(6), true);
    r.mouse(MouseButton::Left, true);
    r.mouse(MouseButton::Right, false);
    let text = r.finish();
    let actions: Vec<_> = text.split_whitespace().filter(|s| !s.ends_with("ms")).collect();
    assert_eq!(actions, ["+Ctrl", "+C", "+M1", "-M1", "-C", "-Ctrl"]);
    assert!(parse_sequence(&text).is_ok());
}
