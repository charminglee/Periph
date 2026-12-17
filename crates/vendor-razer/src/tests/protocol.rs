use super::*;
#[test]
fn battery_response() {
    let req = report(7, 128, &[0, 0]);
    assert_eq!(req[89], 0x85);
    let mut rsp = [0; 91];
    rsp[..11].copy_from_slice(&[0, 2, 31, 0, 0, 0, 2, 7, 128, 0, 255]);
    rsp[89] = 0x7a;
    assert_eq!(decode(&req, &rsp).unwrap(), Some([0, 255].as_slice()));
    for i in [0, 2, 7, 8, 10, 89] {
        let mut bad = rsp;
        bad[i] ^= 1;
        assert!(decode(&req, &bad).is_err())
    }
    for (status, retry) in [(0, true), (1, true), (3, false), (4, false), (5, false)] {
        rsp[1] = status;
        assert_eq!(decode(&req, &rsp).is_ok(), retry);
    }
    rsp[1] = 2;
    rsp[6] = 81;
    rsp[89] = checksum(&rsp);
    assert!(decode(&req, &rsp).is_err());
}

#[test]
fn rejects_short_payload_and_nonfinal_packets() {
    let request = report(4, 0x85, &[0; 7]);
    let mut reply = request;
    reply[1] = 2;
    for (index, value) in [(6, 6), (3, 1), (4, 1), (5, 1)] {
        let mut broken = reply;
        broken[index] = value;
        broken[89] = checksum(&broken);
        assert!(decode(&request, &broken).is_err());
    }
    assert_eq!(decode(&request, &reply).unwrap().unwrap().len(), 7);
}

#[test]
fn only_the_control_collection_is_eligible() {
    let mut interface = Interface {
        number: 0,
        page: 1,
        usage: 2,
        feature: Some(91),
        path: CString::default(),
    };
    assert!(interface.control());
    interface.feature = Some(51);
    assert!(!interface.control());
    interface.feature = Some(91);
    interface.number = 3;
    assert!(!interface.control());
    interface.number = 0;
    interface.usage = 6;
    assert!(!interface.control());
}
