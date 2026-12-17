use super::*;
#[test]
fn stages_round_trip() {
    let mut bytes = [0; 38];
    bytes[..15].copy_from_slice(&[1, 1, 2, 1, 2, 38, 2, 38, 0, 0, 2, 3, 232, 3, 232]);
    let mut s = parse_stages(&bytes).unwrap();
    assert_eq!(s.values[0].x, 550);
    assert_eq!(s.values[1].y, 1000);
    assert_eq!(encode_stages(&s).unwrap(), bytes);
    s.active = 2;
    assert!(encode_stages(&s).is_err());
    bytes[2] = 6;
    assert!(parse_stages(&bytes).is_err());
}
#[test]
fn percentages() {
    for p in 0..=100 {
        assert_eq!(percent(byte(p)), p)
    }
}

#[test]
fn validates_every_stage_number_and_value() {
    for count in 1..=5 {
        let original = Stages {
            active: count - 1,
            values: vec![Dpi { x: 100, y: 35000 }; count],
        };
        let mut data = encode_stages(&original).unwrap();
        assert_eq!(parse_stages(&data).unwrap(), original);
        data[3 + 7 * (count - 1)] = 0;
        assert!(parse_stages(&data).is_err());
        assert!(parse_stages(&data[..37]).is_err());
    }
}

#[test]
fn raw_input_is_restricted_to_the_receiver() {
    assert!(matches_input(r"\\?\HID#vid_1532&pid_00d7&mi_00#mouse"));
    assert!(!matches_input(r"\\?\HID#VID_1532&PID_00CD&MI_00#mouse"));
    assert!(!matches_input("VID_1532&PID_00D70&MI_00"));
}
