use std::collections::BTreeSet;

use super::*;

#[test]
fn physical_keys_have_unique_positions_and_span_sixteen_units() {
    let mut names = BTreeSet::new();
    let mut widths = [0; ROWS];
    let mut positions = BTreeSet::new();
    for key in KEYS {
        assert!(names.insert(key.name));
        assert!(key.col < COLS);
        assert!(positions.insert((key.row, key.col)));
        widths[key.row] += key.width_quarters;
    }
    assert_eq!(widths, [64; ROWS]);
    let holes: Vec<_> = (0..ROWS)
        .flat_map(|r| (0..COLS).map(move |c| (r, c)))
        .filter(|p| !positions.contains(p))
        .collect();
    assert_eq!(holes, [(2, 11), (3, 12), (4, 3), (4, 4), (4, 6), (4, 7), (4, 8)]);
}
