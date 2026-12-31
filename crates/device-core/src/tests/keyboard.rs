use super::*;

#[test]
fn editable_macros_preserve_zero_waits_without_inserting_tap_delays() {
    let mut slot = MacroSlot {
        slot:  1,
        mode:  None,
        count: None,
        steps: vec![],
    };
    assert_eq!(slot.sequence().unwrap(), "");
    slot.mode = Some(MacroMode::NoStop);
    slot.count = Some(1);
    slot.steps = vec![
        MacroStep::Down("Ctrl".into()),
        MacroStep::DelayMs(0),
        MacroStep::Down("M1".into()),
        MacroStep::DelayMs(25),
        MacroStep::Up("M1".into()),
        MacroStep::DelayMs(0),
        MacroStep::Up("Ctrl".into()),
        MacroStep::DelayMs(0),
    ];
    assert_eq!(slot.sequence().unwrap(), "+Ctrl +M1 25ms -M1 -Ctrl");
    slot.mode = Some(MacroMode::Unknown(42));
    assert!(slot.sequence().is_err());
    slot.mode = Some(MacroMode::Retrigger);
    for step in [
        MacroStep::Tap("Z".into()),
        MacroStep::Raw(vec![1, 9]),
        MacroStep::Down("0x71".into()),
        MacroStep::Down("Alt".into()),
    ] {
        slot.steps = vec![step];
        assert!(slot.sequence().is_err());
    }
}
