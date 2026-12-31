use super::*;

#[test]
fn requires_vendor_collection_and_both_report_lengths() {
    let mut interface = Interface {
        number:  1,
        page:    0xFF60,
        usage:   0x61,
        reports: Some([385, 385, 0]),
        release: 0x0212,
        path:    CString::default(),
    };
    assert!(interface.control());
    interface.number = 0;
    assert!(!interface.control());
    interface.number = 1;
    for invalid in [None, Some([384, 385, 0]), Some([385, 0, 0]), Some([385, 385, 91])] {
        interface.reports = invalid;
        assert!(!interface.control());
    }
}

#[test]
fn sends_zero_prefixed_reads_only() {
    let report = read_report(&[0x02, 0x96, 0x23]).unwrap();
    assert_eq!(report[..4], [0, 2, 0x96, 0x23]);
    assert!(report[4..].iter().all(|&b| b == 0));
    for invalid in [
        &[][..],
        &[3, 0x96, 0x23, 1],
        &[2, 0x96, 0x23, 0],
        &[2, 0x96, 8],
        &[2, 0x96, 0x53, 6],
        &[2, 0x96, 0x4D, 8],
        &[2, 0x96, 0x0D, 0, 0, 0, 12, 13],
        &[0x07, 0x41],
        &[0x0E, 7, 28, 28],
        &[0x12, 0, 1, 28],
        &[0x13, 0, 0, 28],
        &[0x20, 0, 0, 0, 72],
        &[0; 385],
    ] {
        assert!(read_report(invalid).is_err(), "{invalid:02X?}");
    }
}

#[test]
fn rejects_unrelated_events_delayed_chunks_and_other_zones() {
    assert!(!matches_reply(&[2, 0x96, 0x23], &[2, 0x96, 0x14, 7]));
    assert!(!matches_reply(&[0x12, 0, 28, 28], &[0x12, 0, 0, 28]));
    let zone = [2, 0x96, 0x53, 4, 0, 50, 50, 255, 0, 0, 0xF0];
    assert!(matches_reply(&[2, 0x96, 0x53, 0xF0], &zone));
    assert!(!matches_reply(&[2, 0x96, 0x53, 4], &zone));
}

#[test]
fn write_allowlist_rejects_calibration_resets_ota_and_malformed_packets() {
    for frame in [
        &[][..],
        &[3, 0x96, 0x08],
        &[3, 0x96, 0x18],
        &[3, 0x96, 0x19],
        &[3, 0x96, 0x1F],
        &[3, 0x96, 0x98],
        &[3, 0x96, 0x15],
        &[6],
        &[10],
        &[11],
        &[16],
        &[3, 0x96, 0x46, 255, 16],
        &[3, 0x96, 0x4E, 1],
        &[3, 0x96, 0x4D, 0, 6, 250],
        &[3, 0x96, 0x4D, 8, 6, 1],
        &[3, 0x96, 0x53, 4, 1, 50, 50, 255, 0, 0, 6],
        &[3, 0x96, 0x26, 2],
        &[3, 0x96, 0x23, 4],
        &[3, 0x96, 0x0B, 0, 0, 3, 233],
        &[3, 0x96, 13, 0, 0, 0, 0, 11, 1],
        &[3, 0x96, 14, 0, 0, 0, 255, 4, 0],
        &[5, 0, 2, 11, 0, 4],
        &[5, 2, 1, 1, 0, 4],
        &[5, 1, 0, 0, 255, 123],
        &[7, 0x41, 10, 0, 10, 1, 2, 3, 50, 0],
        &[15, 0, 0, 2, 1],
        &[15, 0, 1, 1, 1],
        &[0x20, 0, 0, 0, 72, 1, 2, 3],
        &[3; 385],
    ] {
        assert!(check_write(frame).is_err(), "{frame:02X?}");
    }
    assert!(read_report(&[30, 1, 24, 28]).is_ok());
    assert!(read_report(&[30, 1, 52, 28]).is_err());
    assert!(check_write(&[3, 0x96, 0x4D, 7, 6, 249]).is_ok());
}

#[test]
fn flash_markers_and_tail_size_must_match_matrix_offset() {
    let mut chunk = vec![3, 0x96, 0x0D, 0, 0, 0, 66, 11, 2];
    chunk.resize(9 + 9 * 2, 0);
    assert!(check_write(&chunk).is_ok());
    chunk[8] = 1;
    assert!(check_write(&chunk).is_err());
    chunk[8] = 2;
    chunk.push(0);
    assert!(check_write(&chunk).is_err());
}
