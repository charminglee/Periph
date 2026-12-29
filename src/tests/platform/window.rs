use nyui::gpui::{self, DisplayId};

use super::*;

#[test]
fn reads_the_existing_window_json_format() {
    let legacy = r#"{"display":"screen","bounds":{"origin":{"x":125.5,"y":60.75},"size":{"width":1000,"height":700}},"maximized":true}"#;
    let saved: SavedPlacement = serde_json::from_str::<SavedWindow>(legacy).unwrap().into();
    assert_eq!(saved.display_uuid.as_deref(), Some("screen"));
    assert_eq!((saved.x, saved.y), (125.5, 60.75));
    assert_eq!((saved.width, saved.height), (1000., 700.));
    assert!(saved.maximized);
}

#[test]
fn retains_legacy_keys_when_writing_window_json() {
    let state = SavedPlacement {
        display_uuid: Some("screen".into()),
        x:            11.5,
        y:            24.5,
        width:        1000.,
        height:       700.,
        maximized:    true,
    };
    let json = serde_json::to_value(SavedWindow::from(state.clone())).unwrap();
    assert_eq!(json["display"], "screen");
    assert_eq!(json["bounds"]["origin"]["x"], 11.5);
    assert_eq!(json["bounds"]["size"]["height"], 700.);
    assert_eq!(json["maximized"], true);
    assert_eq!(
        SavedPlacement::from(serde_json::from_value::<SavedWindow>(json).unwrap()),
        state
    );
}

#[gpui::test]
fn centers_on_primary_when_secondary_is_missing(cx: &mut gpui::TestAppContext) {
    cx.read(|cx| {
        let saved = SavedWindow {
            display:   "offline".into(),
            bounds:    Bounds::new(point(px(800.), px(550.)), size(px(1000.), px(700.))),
            maximized: false,
        };
        let primary = cx.primary_display().unwrap();
        let restored = plan_restore(Some(&saved.into()), MIN_SIZE, MIN_SIZE, cx);
        assert_eq!(restored.display_id, Some(primary.id()));
        assert_eq!(restored.bounds.get_bounds().center(), primary.visible_bounds().center());
    });
}

#[gpui::test]
fn secondary_position_is_clamped_after_work_area_shrinks(cx: &mut gpui::TestAppContext) {
    let id = DisplayId::new(2);
    cx.simulate_display_added(id, None);
    cx.read(|cx| {
        let display = cx.find_display(id).unwrap();
        let saved = SavedWindow {
            display:   display.uuid().unwrap().to_string(),
            bounds:    Bounds::new(point(px(-20.), px(5000.)), size(px(8000.), px(1.))),
            maximized: true,
        };
        let restored = plan_restore(Some(&saved.into()), MIN_SIZE, MIN_SIZE, cx);
        assert_eq!(restored.display_id, Some(id));
        let bounds = restored.bounds.get_bounds();
        let work = display.visible_bounds();
        assert_eq!(bounds.left(), work.left());
        assert_eq!(bounds.bottom(), work.bottom());
        assert_eq!(bounds.size, size(work.size.width, MIN_SIZE.height));
    });
}
