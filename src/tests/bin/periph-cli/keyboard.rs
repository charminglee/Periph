use super::*;

#[test]
fn keyboard_queries_validate_targets_before_opening_a_device() {
    assert!(matches!(
        KeyboardQuery::parse(&["actuation", "get", "w"]),
        Ok(KeyboardQuery::Actuation(Some("W")))
    ));
    assert!(matches!(
        KeyboardQuery::parse(&["macro", "get", "M8"]),
        Ok(KeyboardQuery::Macro(8))
    ));
    assert!(matches!(
        KeyboardQuery::parse(&["keymap", "get", "fn"]),
        Ok(KeyboardQuery::Keymap(Layer::Fn))
    ));
    for args in [
        &["actuation", "get", "F20"][..],
        &["keymap", "get", "mac"],
        &["macro", "get", "M0"],
        &["macro", "get", "M9"],
        &["slot", "select", "1"],
        &["params", "set", "polling", "1000"],
        &["light", "set", "off"],
        &["macro", "set", "M1"],
        &["reset"],
    ] {
        assert!(KeyboardQuery::parse(args).is_err(), "{args:?}");
    }
}
