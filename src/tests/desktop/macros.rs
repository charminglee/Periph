use super::{Key, Modifiers, MouseButton, Recording, parse_sequence};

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
    let actions: Vec<_> = text
        .split_whitespace()
        .filter(|s| !s.ends_with("ms"))
        .collect();
    assert_eq!(actions, ["+Ctrl", "+C", "+M1", "-M1", "-C", "-Ctrl"]);
    assert!(parse_sequence(&text).is_ok());
}
