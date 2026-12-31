use super::*;

#[test]
fn nothing68_firmware_212_light_reports() {
    let mut packet = [0; 384];
    packet[..10].copy_from_slice(&[0x08, 0x41, 2, 0, 255, 255, 255, 255, 50, 0]);
    let backlight = decode_backlight(&packet);
    assert_eq!(backlight.mode_name.as_deref(), Some("单色常亮"));
    assert_eq!(backlight.brightness_percent, 50);
    assert_eq!((backlight.speed_raw, backlight.speed_percent), (255, 100));
    assert_eq!(backlight.rgb, [255; 3]);
    assert!(!backlight.colorful);

    packet[..11].copy_from_slice(&[0x02, 0x96, 0x53, 4, 0, 50, 50, 255, 0, 0, 0xF0]);
    let logo = decode_zone(&packet);
    assert_eq!(logo.mode_name.as_deref(), Some("关闭"));
    assert_eq!(logo.rgb, [255, 0, 0]);
    assert_eq!(logo.speed_percent, 50);

    packet[..11].copy_from_slice(&[0x02, 0x96, 0x53, 3, 0, 50, 50, 255, 255, 255, 4]);
    assert_eq!(decode_zone(&packet).mode_name.as_deref(), Some("单色常亮"));
    assert_eq!(AMBIENT[usize::from(packet[10])], "TL");
}

#[test]
fn backlight_ids_are_sparse_and_unknown_modes_keep_their_code() {
    let mut packet = [0; 384];
    packet[2] = 41;
    packet[4] = 128;
    assert_eq!(decode_backlight(&packet).mode_name.as_deref(), Some("指尖彩虹"));
    assert_eq!(decode_backlight(&packet).speed_percent, 51);
    packet[2] = 10;
    let unknown = decode_backlight(&packet);
    assert_eq!(unknown.mode, 10);
    assert_eq!(unknown.mode_name, None);
}

#[test]
fn custom_rgb_uses_led_order_including_all_five_spacebar_leds() {
    let mut packet = [0; 384];
    for index in 0..72 {
        packet[5 + index * 3..8 + index * 3].copy_from_slice(&[index as u8, 77, 66]);
    }
    let colors = decode_colors(&packet);
    assert_eq!(colors.len(), 68);
    assert_eq!(colors["ESC"], [[0, 77, 66]]);
    assert_eq!(colors["'"], [[41, 77, 66]]);
    assert_eq!(colors["SPACE"].len(), 5);
    assert_eq!(colors["SPACE"][0], [61, 77, 66]);
    assert_eq!(colors["SPACE"][4], [65, 77, 66]);
    assert_eq!(colors["RALT"], [[66, 77, 66]]);
    assert_eq!(colors["RIGHT"], [[71, 77, 66]]);
}
