use super::*;
use device_core::macros::Playback;
#[test]
fn uses_hid_codes_delays_and_mouse_state_masks() {
    let m = Macro {
        id: 7,
        name: "按住组合".into(),
        playback: Playback::Hold,
        sequence: "Ctrl+C 256ms +M1 +M3 -M1 -M3 WheelUp WheelDown".into(),
    };
    let (data, name) = compile(&m).unwrap();
    assert_eq!(
        data,
        [
            1, 224, 1, 6, 17, 20, 2, 6, 2, 224, 18, 1, 0, 8, 1, 8, 5, 8, 4, 8, 0, 10, 1, 10, 255
        ]
    );
    assert_eq!(name[16..20], 12u32.to_le_bytes());
    assert_eq!(&name[20..32], m.name.as_bytes());
    assert_eq!(chunk(0x1234, 288, 1), [0x12, 0x34, 0, 0, 1, 32, 1, 0]);
    assert_eq!(chunk(4, 0, CHUNK).len(), 79);
}
