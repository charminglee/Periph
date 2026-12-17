use super::*;
#[test]
fn represent_linked_and_split_dpi() {
    let Command::Apply(Setting::Stages(s)) =
        change(&["dpi", "stages", "2", "550", "800:900"]).unwrap()
    else {
        panic!()
    };
    assert_eq!(s.active, 1);
    assert_eq!(s.values, [Dpi { x: 550, y: 550 }, Dpi { x: 800, y: 900 }]);
    assert!(change(&["dpi", "stages", "0", "100"]).is_err());
}

#[test]
fn validated_zone_preview_and_presets() {
    assert!(matches!(
        change(&["light", "preview", "11", "FF0000"]),
        Ok(Command::Preview {
            index: 11,
            color: [255, 0, 0]
        })
    ));
    assert!(change(&["light", "preview", "12", "FF0000"]).is_err());
    assert!(change(&["light", "static", "RRGGBB"]).is_err());
    assert!(
        matches!(change(&["light","preset","audio"]),Ok(Command::Lights(l)) if l.uses(Effect::Audio))
    );
}
