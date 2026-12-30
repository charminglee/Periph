use device_core::buttons::{Action, Button};
use device_core::macros::{Macro, Playback, Shortcut};
use device_core::profiles::Edit;
use nyui::gpui::{Modifiers, ModifiersChangedEvent};

use super::*;

#[gpui::test]
fn changing_a_local_macro_uses_the_resolved_binding_as_the_expected_action(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            let mut state = online();
            let library = Arc::make_mut(&mut state.library);
            library.macros.push(Macro {
                id:       5,
                name:     "复制".into(),
                playback: Playback::Once,
                sequence: "Ctrl+C".into(),
            });
            state.board.bindings.insert(Button::Clutch, Action::MacroTrigger);
            state
                .preferences
                .macro_triggers
                .entry(1)
                .or_default()
                .insert(Button::Clutch, 5);
            ui.sync(state, false, window, cx);
        });
    });
    click(w, "按键映射");
    click(w, "bind-macro-5");
    assert!(commands.try_recv().is_err());
    click(w, "restore-key");
    assert!(matches!(
        commands.try_recv(),
        Ok((
            _,
            Command::Edit {
                edit: Edit::Assign {
                    expected: Action::Macro(5),
                    action: Action::Clutch(_),
                    ..
                },
                ..
            }
        ))
    ));
}

#[gpui::test]
fn shortcut_recorder_waits_for_explicit_binding_and_escape_keeps_previous_chord(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    click(w, "按键映射");
    click(w, "set-key");
    assert!(commands.try_recv().is_err());
    click(w, "record-shortcut");
    assert!(w.debug_bounds("shortcut-recorder").is_some());
    w.simulate_keystrokes("ctrl-shift-k");
    w.run_until_parked();
    let expected = Shortcut::parse("Ctrl+Shift+K").unwrap();
    w.update(|window, cx| {
        let ui = view.read(cx);
        assert_eq!(ui.shortcut, Some(expected));
        assert!(!ui.binding_focus.is_focused(window));
    });
    click(w, "record-shortcut");
    w.simulate_keystrokes("escape");
    w.run_until_parked();
    assert!(commands.try_recv().is_err());
    click(w, "set-key");
    assert!(matches!(
        commands.try_recv(),
        Ok((_, Command::Edit { edit: Edit::Assign { action: Action::Keyboard(k), .. }, .. })) if k == expected
    ));
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn shortcut_recorder_handles_single_keys_modifier_release_and_target_changes(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    click(w, "按键映射");
    click(w, "record-shortcut");
    w.simulate_keystrokes("f5");
    w.run_until_parked();
    w.update(|_, cx| assert_eq!(view.read(cx).shortcut, Some(Shortcut::parse("F5").unwrap())));
    click(w, "record-shortcut");
    w.simulate_event(ModifiersChangedEvent {
        modifiers: Modifiers {
            control: true,
            ..Default::default()
        },
        ..Default::default()
    });
    w.simulate_event(ModifiersChangedEvent::default());
    w.run_until_parked();
    w.update(|_, cx| assert_eq!(view.read(cx).shortcut, Some(Shortcut::parse("Ctrl").unwrap())));
    click(w, "record-shortcut");
    click(w, "key-7");
    w.update(|window, cx| {
        let ui = view.read(cx);
        assert!(!ui.binding_focus.is_focused(window));
        assert!(ui.shortcut.is_none());
    });
    assert!(commands.try_recv().is_err());
}
