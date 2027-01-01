use device_core::gamepad::Battery;
use device_core::profiles::{Library, Profile};
use device_core::{Dpi, Readings};
use nyui_lite::layout::layout;
use nyui_lite::render::Renderer;
use nyui_lite::ui::Size;

use super::*;

#[path = "../../keyboard.rs"]
mod keyboard;

fn mouse(level: u8) -> Snapshot {
    Snapshot {
        model: vendor_razer::MODEL.into(),
        connection: Connection::Online,
        values: Readings {
            battery: Some(level),
            charging: Some(false),
            dpi: Some(Dpi { x: 1600, y: 1600 }),
            polling: Some(1000),
            ..Default::default()
        },
        library: Library {
            profiles: vec![Profile {
                id:       7,
                name:     "FPS 竞技".into(),
                programs: vec![],
                preset:   Default::default(),
            }],
            ..Default::default()
        }
        .into(),
        current_profile: Some(7),
        ..Default::default()
    }
}

#[test]
fn hover_requires_one_continuous_second_and_fires_once() {
    let mut view = Flyout::new().unwrap();
    let start = Instant::now();
    let rect = Some(ScreenRect::from_origin((50, 100), (24, 24)));
    let ms = |n| start + Duration::from_millis(n);
    view.on_event(TrayEvent::PointerEntered, start);
    assert_eq!(view.take_anchor(ms(900), None), None);
    assert_eq!(view.take_anchor(ms(1000), rect), None);
    view.on_event(TrayEvent::PointerEntered, ms(1100));
    assert_eq!(view.take_anchor(ms(2099), rect), None);
    assert_eq!(view.take_anchor(ms(2100), rect), rect);
    assert_eq!(view.take_anchor(ms(2200), rect), None);
}

#[test]
fn clicks_and_taskbar_restarts_cancel_pending_hover() {
    let mut view = Flyout::new().unwrap();
    let now = Instant::now();
    for event in [
        TrayEvent::PrimaryClick,
        TrayEvent::ContextMenu,
        TrayEvent::TaskbarCreated,
    ] {
        view.on_event(TrayEvent::PointerEntered, now);
        view.on_event(event, now + Duration::from_millis(999));
        assert_eq!(
            view.take_anchor(now + Duration::from_secs(1), Some(ScreenRect::default())),
            None
        );
    }
}

fn labels(devices: &[Snapshot], keyboard: &KeyboardSnapshot) -> Vec<Text> {
    labels_with_pads(devices, keyboard, &[])
}

fn labels_with_pads(devices: &[Snapshot], keyboard: &KeyboardSnapshot, pads: &[Gamepad]) -> Vec<Text> {
    let root = panel(&theme_tokens(), devices, keyboard, pads, &CustomCards::default());
    let mut texts = Vec::new();
    layout(&root, Size::new(800., 1200.), |t, _| {
        texts.push(t.clone());
        Ok(Size::new(50., t.style.line_height))
    })
    .unwrap();
    texts
}

#[test]
fn gamepad_cards_count_each_controller_and_keep_its_edition_when_disconnected() {
    let mut pads = [
        ("DualSense 无线控制器 《原神》限定版", Model::DualSense, Transport::Usb),
        ("DualSense 无线控制器", Model::DualSense, Transport::Bluetooth),
        ("Xbox Series X/S 无线控制器", Model::XboxSeries, Transport::Usb),
        ("Xbox Series X/S 无线控制器 2", Model::XboxSeries, Transport::Bluetooth),
    ]
    .map(|(name, model, transport)| Gamepad {
        model,
        transport,
        name: name.into(),
        connection: Connection::Online,
        ..Default::default()
    });
    pads[0].color_code = Some("ZE".into());
    let labels = labels_with_pads(&[mouse(80)], &keyboard::snapshot(), &pads);
    assert!(labels.iter().any(|t| t.content == "6/6 在线"));
    let names: Vec<_> = labels.iter().map(|t| t.content.as_str()).collect();
    assert!(names.ends_with(&[
        "PS5",
        "·",
        "USB · 有线连接",
        "DualSense 无线控制器 《原神》限定版",
        "PS5",
        "·",
        "蓝牙 · 无线连接",
        "DualSense 无线控制器",
        "XBOX",
        "·",
        "USB · 有线连接",
        "Xbox Series X/S 无线控制器",
        "XBOX",
        "·",
        "蓝牙 · 无线连接",
        "Xbox Series X/S 无线控制器 2",
    ]));
    pads[0].connection = Connection::Missing;
    let labels = labels_with_pads(&[mouse(80)], &keyboard::snapshot(), &pads);
    assert!(labels.iter().any(|t| t.content == "5/6 在线"));
    let brand = labels.iter().position(|t| t.content == "PS5").unwrap();
    assert_eq!(labels[brand].color, theme_tokens().colors.control_thumb);
    assert_eq!(labels[brand + 2].content, "离线");
    let name = labels.iter().find(|t| t.content == vendor_atk::MODEL).unwrap();
    for pad in &pads {
        let label = labels.iter().find(|t| t.content == pad.name).unwrap();
        assert_eq!(label.style, name.style);
        let expected = if pad.connection == Connection::Online {
            name.color
        } else {
            theme_tokens().colors.control_thumb
        };
        assert_eq!(label.color, expected);
    }
}

#[test]
fn gamepad_cards_show_each_live_battery_and_drop_stale_values_on_disconnect() {
    let mut pads = [
        (Model::DualSense, Transport::Usb, 100, ChargeStatus::Full),
        (Model::XboxSeries, Transport::Usb, 70, ChargeStatus::Charging),
        (Model::XboxSeries, Transport::Bluetooth, 58, ChargeStatus::Unknown),
    ]
    .map(|(model, transport, level, status)| Gamepad {
        model,
        transport,
        connection: Connection::Online,
        name: format!("手柄 {level}"),
        battery: Some(Battery {
            level,
            status,
            updated: 123,
        }),
        ..Default::default()
    });
    let labels = labels_with_pads(&[mouse(40)], &keyboard::snapshot(), &pads);
    let readings: Vec<_> = labels
        .windows(2)
        .filter(|pair| pair[0].content.ends_with('%'))
        .map(|pair| (pair[0].content.as_str(), pair[1].content.as_str()))
        .collect();
    assert_eq!(
        readings,
        [
            ("40%", "未充电"),
            ("100%", "已充满"),
            ("≈70%", "充电中"),
            ("58%", "充电状态未知")
        ]
    );
    pads[0].connection = Connection::Missing;
    pads[1].connection = Connection::Unresponsive;
    pads[2].battery = None;
    let labels = labels_with_pads(&[], &keyboard::snapshot(), &pads);
    assert!(!labels.iter().any(|t| t.content.ends_with('%')));
    for pad in &pads {
        let label = labels.iter().find(|t| t.content == pad.name).unwrap();
        let colors = theme_tokens().colors;
        assert_eq!(
            label.color,
            if pad.connection == Connection::Online {
                colors.text
            } else {
                colors.control_thumb
            }
        );
    }
}

#[test]
fn custom_cards_reload_names_share_thumbnails_and_fall_back_when_removed() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(".tmp")
        .join(format!("custom-tray-{}", std::process::id()));
    let image = DeviceImage {
        file:  format!("{}.png", "a".repeat(64)),
        cover: true,
    };
    let mut settings = Customizations::default();
    settings.mouse.alias = Some("绘图鼠标".into());
    settings.mouse.image = Some(image.clone());
    settings.keyboard.alias = Some("工作键盘".into());
    settings.keyboard.image = Some(image.clone());
    settings.save(&dir).unwrap();
    let path = dir.join(&image.file);
    fs::write(&path, THUMBNAILS[0].1).unwrap();
    fs::write(path.with_extension("thumb.png"), THUMBNAILS[0].1).unwrap();
    let pad = Gamepad {
        name: "一号".into(),
        image: Some(image.clone()),
        ..Default::default()
    };
    let mut view = Flyout::new().unwrap();
    let pads = std::slice::from_ref(&pad);
    view.custom.refresh(&mut view.window, &dir, pads);
    let id = view.custom.thumbnail(Some(&image), MOUSE);
    assert!(id.0 > (THUMBNAILS.len() + GAMEPAD_THUMBNAILS.len()) as u64);
    assert_eq!(view.custom.images.len(), 1);
    let root = panel(&view.theme, &[mouse(80)], &keyboard::snapshot(), pads, &view.custom);
    let mut names = Vec::new();
    layout(&root, Size::new(800., 1200.), |text, _| {
        names.push(text.content.clone());
        Ok(Size::new(50., text.style.line_height))
    })
    .unwrap();
    for name in ["绘图鼠标", "工作键盘", "一号"] {
        assert!(names.iter().any(|label| label == name));
    }
    let original = gamepad_card(&view.theme, &pad, &CustomCards::default());
    assert_ne!(gamepad_card(&view.theme, &pad, &view.custom), original);
    Customizations::default().save(&dir).unwrap();
    view.custom.refresh(&mut view.window, &dir, pads);
    assert!(view.custom.settings.mouse.alias.is_none());
    assert_eq!(view.custom.thumbnail(Some(&image), MOUSE), id);
    fs::remove_file(&path).unwrap();
    view.custom.refresh(&mut view.window, &dir, pads);
    assert!(view.custom.images.is_empty());
    assert_eq!(gamepad_card(&view.theme, &pad, &view.custom), original);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn gamepad_thumbnail_depends_on_model_and_color_even_when_offline() {
    let theme = theme_tokens();
    let mut pad = Gamepad {
        name: "一号".into(),
        connection: Connection::Missing,
        ..Default::default()
    };
    let standard = gamepad_card(&theme, &pad, &CustomCards::default());
    pad.color_code = Some("ZZ".into());
    assert_eq!(gamepad_card(&theme, &pad, &CustomCards::default()), standard);
    pad.color_code = Some("ZE".into());
    assert_ne!(gamepad_card(&theme, &pad, &CustomCards::default()), standard);
    pad.model = Model::XboxSeries;
    let series = gamepad_card(&theme, &pad, &CustomCards::default());
    pad.color_code = None;
    assert_eq!(gamepad_card(&theme, &pad, &CustomCards::default()), series);
    pad.model = Model::XboxElite2;
    let elite = gamepad_card(&theme, &pad, &CustomCards::default());
    assert_ne!(elite, series);
    pad.model = Model::XboxOneS;
    let one = gamepad_card(&theme, &pad, &CustomCards::default());
    assert_ne!(one, series);
    assert_ne!(one, elite);
}

#[test]
fn gamepads_share_the_keyboard_header_and_render_their_own_thumbnails() {
    let mut renderer = Renderer::new().unwrap();
    for (id, bytes) in THUMBNAILS {
        renderer.load_image(id, bytes).unwrap();
    }
    for (_, id, bytes) in gamepad_thumbnails() {
        renderer.load_image(id, bytes).unwrap();
    }
    let mut pads = [
        Gamepad {
            product_name: Some("DualSense Wireless Controller".into()),
            edition: Some("《原神》限定版".into()),
            color_code: Some("ZE".into()),
            transport: Transport::Usb,
            connection: Connection::Online,
            ..Default::default()
        },
        Gamepad {
            model: Model::XboxSeries,
            transport: Transport::Bluetooth,
            connection: Connection::Online,
            ..Default::default()
        },
    ];
    pads[0].name = pads[0].default_name();
    pads[1].name = pads[1].default_name();
    assert_eq!(pads[0].name, "DualSense 无线控制器 《原神》限定版");
    assert_eq!(pads[1].name, "Xbox Series X/S 无线控制器");
    let root = panel(
        &theme_tokens(),
        &[mouse(80)],
        &keyboard::snapshot(),
        &pads,
        &CustomCards::default(),
    );
    let size = Size::new(800., 800.);
    let tree = layout(&root, size, |t, _| Ok(Size::new(40., t.style.line_height))).unwrap();
    let icons: Vec<_> = tree
        .layers
        .iter()
        .map(|layer| layer.bounds)
        .filter(|r| r.width == 28. && r.height == 28.)
        .collect();
    assert_eq!(icons.len(), 4);
    assert!(icons.iter().all(|r| r.x == icons[0].x));
    assert_eq!(icons[3].y - icons[2].y, 70.);
    for dpi in [96, 120, 144] {
        let frame = renderer.render(&root, size, dpi, Default::default()).unwrap();
        let scale = |dip: f32| (dip * dpi as f32 / 96.).round() as i32 + frame.shadow_pad_px;
        let pixel = |x, y| {
            let i = ((scale(y) * frame.width_px + scale(x)) * 4) as usize;
            &frame.bgra[i..i + 4]
        };
        let sample = |r: Rect| pixel(r.x + 14., r.y + 9.);
        assert_ne!(sample(icons[2]), &[17, 17, 17, 255]);
        assert_ne!(sample(icons[3]), &[17, 17, 17, 255]);
        assert_ne!(sample(icons[2]), sample(icons[3]));
    }
}

#[test]
fn tray_waits_for_profile_activation_before_showing_the_saved_name() {
    let mut state = mouse(75);
    state.current_profile = None;
    state.restoring_profile = true;
    let text = labels(&[state], &keyboard::snapshot());
    assert!(text.iter().any(|t| t.content == "正在恢复配置…"));
    assert!(
        !text
            .iter()
            .any(|t| matches!(t.content.as_str(), "未启用配置" | "FPS 竞技"))
    );
}

#[test]
fn cards_follow_icon_priority_and_keep_brand_green_until_disconnected() {
    let mut charging = mouse(15);
    charging.values.charging = Some(true);
    let mut sleeping = mouse(80);
    sleeping.idle = true;
    let mut missing = mouse(2);
    missing.connection = Connection::Missing;
    let text = labels(&[missing, sleeping, charging, mouse(15)], &keyboard::snapshot());
    let strings: Vec<_> = text.iter().map(|t| t.content.as_str()).collect();
    assert!(strings.contains(&"4/5 在线"));
    let statuses: Vec<_> = strings
        .iter()
        .copied()
        .filter(|s| matches!(*s, "电量偏低" | "充电中" | "休眠中" | "未连接"))
        .collect();
    assert_eq!(statuses, ["电量偏低", "充电中", "休眠中", "未连接"]);
    let colors: Vec<_> = text.iter().filter(|t| t.content == "RAZER").map(|t| t.color).collect();
    let green = Color::rgb(0x44D62C);
    assert_eq!(colors, [green, green, green, Color::rgb(0x71717A)]);
    let names: Vec<_> = text
        .iter()
        .filter(|t| t.content.ends_with("幻影白"))
        .map(|t| t.color)
        .collect();
    let c = theme_tokens().colors;
    assert_eq!(names, [c.text, c.text, c.text, c.control_thumb]);
    assert!(!strings.contains(&"2%"));
    assert!(strings.contains(&"未检测到接收器"));
    assert_eq!(strings.iter().filter(|s| **s == "FPS 竞技").count(), 3);
}

#[test]
fn keyboard_shows_switches_only_in_the_menu_and_leaves_battery_to_the_mouse() {
    let mut state = keyboard::snapshot();
    let text = labels(&[mouse(32)], &state);
    let content: Vec<_> = text.iter().map(|t| t.content.as_str()).collect();
    assert!(content.contains(&"2/2 在线"));
    assert_eq!(content.iter().filter(|s| s.ends_with('%')).count(), 1);
    assert!(content.ends_with(&["ATK", "·", "USB · 有线连接", vendor_atk::MODEL, "8000 Hz", "板载配置 1"]));
    assert_eq!(
        keyboard_tags(&state, true),
        ["8000 Hz", "RT 开启", "Win 未锁", "板载配置 1"]
    );
    assert!(
        text.iter()
            .any(|t| t.content == "ATK" && t.color == Color::rgb(0xFF4F00))
    );

    let data = state.data.as_mut().unwrap();
    data.active_slot = 4;
    data.params.win_lock = true;
    data.actuation.keys.get_mut("W").unwrap().rt = false;
    state.slot_names[3] = "办公".into();
    assert_eq!(keyboard_tags(&state, true), ["8000 Hz", "RT 关闭", "Win 已锁", "办公"]);
    assert_eq!(keyboard_tags(&state, false), ["8000 Hz", "办公"]);

    state.connection = Connection::Missing;
    let text = labels(&[mouse(41)], &state);
    assert!(
        text.iter()
            .any(|t| t.content == vendor_atk::MODEL && t.color == theme_tokens().colors.control_thumb)
    );
    assert!(text.iter().any(|t| t.content == "1/2 在线"));
    assert!(
        text.iter()
            .any(|t| t.content == "ATK" && t.color == theme_tokens().colors.control_thumb)
    );
    assert!(
        !text
            .iter()
            .any(|t| matches!(t.content.as_str(), "办公" | "8000 Hz" | "RT 关闭"))
    );
}

#[test]
fn profile_uses_the_remaining_row_or_wraps_to_the_full_track_width() {
    let root = panel(
        &theme_tokens(),
        &[mouse(41)],
        &keyboard::snapshot(),
        &[],
        &CustomCards::default(),
    );
    for (dpi_width, expected_y) in [(52., 139.), (150., 167.)] {
        let result = layout(&root, Size::new(800., 600.), |t, _| {
            let width = match t.content.as_str() {
                "1600 DPI" => dpi_width,
                "1000 Hz" => 48.,
                _ => 60.,
            };
            Ok(Size::new(width, t.style.line_height))
        })
        .unwrap();
        let profile = result
            .layers
            .iter()
            .map(|item| item.bounds)
            .find(|b| b.height == 22. && b.x + b.width == 308.)
            .unwrap();
        assert_eq!(profile.x + profile.width, 308.);
        assert_eq!(profile.y, expected_y);
        assert_eq!(profile.height, 22.);
        if dpi_width == 150. {
            assert_eq!(profile.x, 24.);
        }
        let [.., rate, slot] = result.layers.as_slice() else {
            panic!("缺少键盘回报率或板载配置");
        };
        assert_eq!(rate.bounds.y, slot.bounds.y);
        assert_eq!(slot.bounds.x + slot.bounds.width, 308.);
    }
}

#[test]
fn renders_at_both_scales_with_status_colored_progress() {
    let mut renderer = Renderer::new().unwrap();
    for (id, bytes) in THUMBNAILS {
        renderer.load_image(id, bytes).unwrap();
    }
    let theme = theme_tokens();
    let mut charging = mouse(15);
    charging.values.charging = Some(true);
    let mut sleeping = mouse(58);
    sleeping.idle = true;
    let mut missing = mouse(50);
    missing.connection = Connection::Missing;
    for (device, color) in [
        (mouse(41), 0x34D399),
        (mouse(15), 0xFACC15),
        (charging, 0x38BDF8),
        (sleeping, 0xA1A1AA),
        (missing, 0x232327),
    ] {
        let root = panel(&theme, &[device], &keyboard::snapshot(), &[], &CustomCards::default());
        for dpi in [96, 120] {
            let frame = renderer
                .render(&root, Size::new(800., 600.), dpi, Default::default())
                .unwrap();
            let scale = |v: i32| v * dpi as i32 / 96;
            let pad = frame.shadow_pad_px;
            assert_eq!(frame.width_px - 2 * pad, scale(332));
            let pixel = |x, y| {
                let index = (((scale(y) + pad) * frame.width_px + scale(x) + pad) * 4) as usize;
                &frame.bgra[index..index + 4]
            };
            let Color { r, g, b, a } = Color::rgb(color);
            assert_eq!(pixel(36, 126), [b, g, r, a]);
            assert_eq!(pixel(290, 126), [0x27, 0x23, 0x23, 255]);
        }
    }
}
