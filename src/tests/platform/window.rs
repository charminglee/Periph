use super::*;

#[test]
fn follows_display_to_negative_coordinates() {
    let saved = Bounds::new(point(px(125.), px(60.)), size(px(1000.), px(700.)));
    let work = Bounds::new(point(px(-1600.), px(-900.)), size(px(1600.), px(860.)));
    let restored = fit(saved, work, false);
    assert_eq!(restored.origin, point(px(-1475.), px(-840.)));
    assert_eq!(restored.size, saved.size);
}

#[test]
fn centers_on_primary_when_secondary_is_missing() {
    let saved = Bounds::new(point(px(800.), px(550.)), size(px(1000.), px(700.)));
    let work = Bounds::new(point(px(0.), px(0.)), size(px(1600.), px(860.)));
    assert_eq!(fit(saved, work, true).origin, point(px(300.), px(80.)));
}

#[test]
fn clamps_position_and_size_after_work_area_shrinks() {
    let saved = Bounds::new(point(px(-20.), px(650.)), size(px(1800.), px(700.)));
    let work = Bounds::new(point(px(1920.), px(0.)), size(px(1280.), px(800.)));
    let restored = fit(saved, work, false);
    assert_eq!(restored.origin, point(px(1920.), px(100.)));
    assert_eq!(restored.size, size(px(1280.), px(700.)));
}

#[test]
fn uses_target_dpi_for_normal_bounds_when_maximized() {
    let placement = Placement {
        display_id: DisplayId::new(1),
        bounds: Bounds::new(point(px(-1200.), px(80.)), size(px(1000.), px(700.))),
        maximized: true,
        scale: 1.5,
    };
    let mut state = WINDOWPLACEMENT::default();
    placement.apply(&mut state);
    let rect = state.rcNormalPosition;
    assert_eq!((rect.left, rect.top), (-1800, 120));
    assert_eq!((rect.right, rect.bottom), (-300, 1170));
    assert_eq!(state.showCmd, SW_SHOWMAXIMIZED as u32);
}
