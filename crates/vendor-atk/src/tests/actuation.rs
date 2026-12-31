use super::*;

#[test]
fn nothing68_firmware_212_actuation_reports() {
    let mut limits = [0; 384];
    limits[..15].copy_from_slice(&[0x02, 0x96, 0x24, 12, 128, 0, 100, 0, 5, 12, 128, 0, 10, 0, 5]);
    let mut deadzone = [0; 384];
    deadzone[..7].copy_from_slice(&[0x02, 0x96, 0x0B, 0, 160, 0, 160]);
    let mut travel = [[0; 2]; MATRIX_LEN];
    let mut rt = [[0; 5]; MATRIX_LEN];
    travel[..12].fill([0x05, 0xDC]);
    rt[..4].fill([0, 1, 0xF4, 1, 0xF4]);
    let data = decode(&limits, &deadzone, &travel, &rt).unwrap();
    assert_eq!(
        (data.travel.max_um, data.travel.min_um, data.travel.step_um),
        (3200, 100, 5)
    );
    assert_eq!((data.rt.max_um, data.rt.min_um, data.rt.step_um), (3200, 10, 5));
    assert_eq!((data.top_deadzone_um, data.bottom_deadzone_um), (160, 160));
    let esc = &data.keys["ESC"];
    assert_eq!(esc.travel_um, 1500);
    assert!(!esc.rt);
    assert_eq!((esc.up_um, esc.down_um), (500, 500));
}

#[test]
fn travel_and_rt_use_matrix_positions_and_big_endian_micrometres() {
    let mut limits = [0; 384];
    limits[3..15].copy_from_slice(&[12, 228, 0, 100, 0, 10, 7, 208, 0, 50, 0, 1]);
    let mut deadzone = [0; 384];
    deadzone[3..7].copy_from_slice(&[0, 160, 1, 44]);
    let mut travel = [[0; 2]; MATRIX_LEN];
    let mut rt = [[0; 5]; MATRIX_LEN];
    travel[COLS + 2] = [5, 221];
    rt[COLS + 2] = [1, 0, 150, 1, 244];
    let data = decode(&limits, &deadzone, &travel, &rt).unwrap();
    assert_eq!(data.keys.len(), 68);
    assert_eq!(data.top_deadzone_um, 160);
    assert_eq!(data.bottom_deadzone_um, 300);
    assert_eq!(
        (data.travel.max_um, data.travel.min_um, data.travel.step_um),
        (3300, 100, 10)
    );
    assert_eq!((data.rt.max_um, data.rt.min_um, data.rt.step_um), (2000, 50, 1));
    let w = &data.keys["W"];
    assert_eq!(w.travel_um, 1501);
    assert!(w.rt);
    assert_eq!((w.up_um, w.down_um), (150, 500));
    assert!(!data.keys["E"].rt);
}

#[test]
fn matrix_offsets_count_keys_and_discard_tail_padding() {
    let mut offset = 0;
    let matrix = read_matrix::<5>(0x0E, 4, |request| {
        assert_eq!(request, [0x02, 0x96, 0x0E, 0, 0, 0, offset, 4]);
        let mut packet = [0; 384];
        packet[..8].copy_from_slice(request);
        for record in packet[8..28].chunks_mut(5) {
            record.fill(offset);
            offset += 1;
        }
        Ok(packet)
    })
    .unwrap();
    assert_eq!(offset, 76);
    assert_eq!(matrix[4], [4; 5]);
    assert_eq!(matrix[74], [74; 5]);
}

#[test]
fn unknown_rt_flags_are_not_reported_as_disabled() {
    let mut rt = [[0; 5]; MATRIX_LEN];
    rt[0][0] = 2;
    assert!(decode(&[0; 384], &[0; 384], &[[0; 2]; MATRIX_LEN], &rt).is_err());
}

#[test]
fn rejects_invalid_limits_and_overlapping_deadzones_before_display() {
    let mut limits = [0; 384];
    limits[3..15].copy_from_slice(&[3, 232, 0, 100, 0, 5, 12, 128, 0, 10, 0, 5]);
    let valid = |limits: &[u8; 384], top: u16, bottom: u16| {
        let mut deadzone = [0; 384];
        deadzone[3..5].copy_from_slice(&top.to_be_bytes());
        deadzone[5..7].copy_from_slice(&bottom.to_be_bytes());
        decode(limits, &deadzone, &[[0; 2]; 75], &[[0; 5]; 75]).is_ok()
    };
    assert!(valid(&limits, 500, 500));
    assert!(!valid(&limits, 500, 505));
    assert!(!valid(&limits, 10, 950));
    assert!(!valid(&limits, 0, 65535));
    for offset in [3, 7, 9, 13] {
        let mut invalid = limits;
        invalid[offset..offset + 2].fill(0);
        assert!(!valid(&invalid, 0, 0));
    }
    limits[5..7].copy_from_slice(&1200u16.to_be_bytes());
    assert!(!valid(&limits, 0, 0));
}
