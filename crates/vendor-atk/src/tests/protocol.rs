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
