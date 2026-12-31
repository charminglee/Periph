use super::*;

#[test]
fn decodes_firmware_212_with_auto_rollover_and_inverted_ai_flag() {
    let mut features = [0; 384];
    features[..9].copy_from_slice(&[2, 0x96, 0x11, 0, 0, 0, 0, 1, 1]);
    let params = decode(&features, 1, 0, 3, 0).unwrap();
    assert!(!params.win_lock);
    assert!(params.anti_mistouch);
    assert!(params.ai_match);
    assert_eq!(params.nkro, Rollover::Auto);
    assert!(params.nkro_active);
    assert_eq!(params.polling_hz, 1000);
    assert_eq!(params.sleep_minutes, None);
}

#[test]
fn handles_all_rates_and_rejects_unknown_fields() {
    let mut features = [0; 384];
    for (index, hz) in [8000, 4000, 2000, 1000].into_iter().enumerate() {
        let params = decode(&features, 0, 1, index as u8, 30).unwrap();
        assert_eq!(params.polling_hz, hz);
        assert!(!params.ai_match);
        assert_eq!(params.sleep_minutes, Some(30));
    }
    assert!(decode(&features, 0, 0, 4, 0).is_err());
    assert!(decode(&features, 0, 2, 0, 0).is_err());
    features[7] = 3;
    assert!(decode(&features, 0, 0, 0, 0).is_err());
}
