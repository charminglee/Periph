use device_core::gamepad::{Battery, ChargeStatus, Input, Model};
use nyui::gpui::NavigationDirection::{Back, Forward};
use nyui::gpui::test::TestQueryExt as _;
use nyui::gpui::{self, TestAppContext, px, size};
use tokio::sync::mpsc;

use super::{Connection, Device, Gamepad, GamepadCommand, GamepadSnapshot, Key, Reading, Transport, Update};
use crate::desktop::tests::{click, setup_with_updates, side_button};

const GENSHIN: &str = "DualSense 无线控制器 《原神》限定版";
const WOLVERINE: &str = "DualSense 无线控制器 《漫威金刚狼》艾德曼合金限定版";
const XBOX: &str = "Xbox Series X/S 无线控制器";

fn devices() -> GamepadSnapshot {
    let pad = |id, model: Model, transport| Gamepad {
        id,
        generation: id + 10,
        model,
        product_name: Some(
            if model.is_sony() {
                "DualSense Wireless Controller"
            } else if transport == Transport::Usb {
                "Controller (Xbox One For Windows)"
            } else {
                "Xbox Wireless Controller"
            }
            .to_owned(),
        ),
        pid: if model.is_sony() { 0x0CE6 } else { 0x0B13 },
        name: format!("{} {id}", model.label()),
        transport,
        connection: Connection::Online,
        ..Default::default()
    };
    GamepadSnapshot {
        devices: vec![
            Gamepad {
                edition: Some("《原神》限定版".into()),
                color_code: Some("ZE".into()),
                name: GENSHIN.into(),
                ..pad(1, Model::DualSense, Transport::Usb)
            },
            pad(2, Model::DualSense, Transport::Bluetooth),
            pad(3, Model::XboxSeries, Transport::Usb),
            pad(4, Model::XboxSeries, Transport::Bluetooth),
        ],
        error:   None,
    }
}

#[gpui::test]
fn device_switcher_and_menu_show_full_names_for_all_devices_at_minimum_width(cx: &mut TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let (_, w, _) = setup_with_updates(cx, rx);
    w.simulate_resize(size(px(870.), px(610.)));
    let mut snapshot = devices();
    let pad = &mut snapshot.devices[0];
    pad.alias = None;
    pad.color_code = Some("ZK".into());
    pad.edition = Some("《漫威金刚狼》艾德曼合金限定版".into());
    pad.name = pad.default_name();
    tx.try_send(Update::Gamepads(snapshot)).unwrap();
    w.update(|window, _| window.activate_window());
    w.run_until_parked();
    let hover = |w: &mut gpui::VisualTestContext, id| {
        let target = w.debug_bounds(id).unwrap();
        w.simulate_mouse_move(gpui::point(px(2.), px(3.)), None, Default::default());
        w.run_until_parked();
        w.simulate_mouse_move(target.center(), None, Default::default());
        w.run_until_parked();
        w.executor().advance_clock(std::time::Duration::from_secs(1));
        w.run_until_parked();
        w.debug_bounds("device-name-tip")
            .unwrap_or_else(|| panic!("未显示 {id} 的名称提示"))
            .size
    };
    let mouse = hover(w, "device-switcher");
    click(w, "device-switcher");
    assert_eq!(hover(w, "current-device"), mouse);
    let keyboard = hover(w, "keyboard-device");
    assert_ne!(mouse, keyboard);
    click(w, "keyboard-device");
    assert_eq!(hover(w, "device-switcher"), keyboard);
    click(w, "device-switcher");
    let label = format!("{WOLVERINE} · USB 有线");
    let menu = w.debug_bounds("gamepad-device-1").unwrap();
    w.update(|window, _| assert_eq!(window.find_by_label(&label).bounds(), menu));
    let controller = hover(w, "gamepad-device-1");
    click(w, "gamepad-device-1");
    let switcher = w.debug_bounds("device-switcher").unwrap();
    w.update(|window, _| assert_eq!(window.find_by_label(&label).bounds(), switcher));
    assert_eq!(hover(w, "device-switcher"), controller);
    assert!(controller.width > switcher.size.width, "{controller:?}");
}

#[gpui::test]
fn controller_card_matches_the_mouse_and_keeps_its_layout_when_disconnected(cx: &mut TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let (view, w, _) = setup_with_updates(cx, rx);
    w.update(|_, cx| {
        view.update(cx, |ui, cx| {
            ui.state.values.firmware = Some("2.51".into());
            cx.notify();
        })
    });
    w.simulate_resize(size(px(1044.), px(764.)));
    w.run_until_parked();
    let logo = w.debug_bounds("razer-wordmark").unwrap();
    let title = w.debug_bounds("Basilisk V3 Pro 35K 幻影白").unwrap();
    assert!(w.debug_bounds("HyperSpeed · 2.4 GHz · 固件 v2.51").is_some());
    let mut snapshot = devices();
    snapshot.devices[0].firmware = Some("0630".into());
    tx.try_send(Update::Gamepads(snapshot.clone())).unwrap();
    click(w, "device-switcher");
    click(w, "gamepad-device-1");
    let name = w.debug_bounds(GENSHIN).unwrap();
    assert!(w.debug_bounds("USB · 有线连接 · 固件 v0630").is_some());
    let photo = w.debug_bounds("product-photo").unwrap();
    let status = w.debug_bounds("已连接").unwrap();
    let ps5 = w.debug_bounds("ps5-wordmark").unwrap();
    assert_eq!(ps5.origin, logo.origin);
    assert_eq!(ps5.size.height, logo.size.height);
    assert_eq!(name.origin, title.origin);
    assert!(name.size.height <= title.size.height * 2. + px(0.5));
    snapshot.devices[0].connection = Connection::Missing;
    tx.try_send(Update::Gamepads(snapshot)).unwrap();
    w.run_until_parked();
    assert_eq!(w.debug_bounds("ps5-wordmark"), Some(ps5));
    assert_eq!(w.debug_bounds(GENSHIN), Some(name));
    assert_eq!(w.debug_bounds("product-photo"), Some(photo));
    assert_eq!(w.debug_bounds("已断开").unwrap().origin, status.origin);
    assert!(w.debug_bounds("USB · 有线连接").is_none());
}

#[gpui::test]
fn device_rows_show_a_connection_dot_only_when_there_is_no_battery(cx: &mut TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let (_, w, _) = setup_with_updates(cx, rx);
    let mut snapshot = devices();
    snapshot.devices[0].alias = Some("一号".into());
    snapshot.devices[0].name = "一号".into();
    snapshot.devices[0].battery = Some(Battery {
        level:   65,
        status:  ChargeStatus::Charging,
        updated: 123,
    });
    snapshot.devices[3].connection = Connection::Missing;
    tx.try_send(Update::Gamepads(snapshot.clone())).unwrap();
    click(w, "device-switcher");
    assert!(w.debug_bounds("current-device-status-dot").is_none());
    assert!(w.debug_bounds("gamepad-device-1-status-dot").is_none());
    let menu = w.debug_bounds("gamepad-device-1").unwrap();
    w.update(|window, _| assert_eq!(window.find_by_label("一号 · USB 有线 · 电量 65%").bounds(), menu));
    for (id, online) in [
        ("keyboard-device-status-dot", false),
        ("gamepad-device-2-status-dot", true),
        ("gamepad-device-3-status-dot", true),
        ("gamepad-device-4-status-dot", false),
    ] {
        let dot = w.debug_bounds(id).unwrap();
        assert_eq!(dot.size, size(px(6.), px(6.)));
        w.update(|window, cx| {
            let colors = nyui::theme::ThemeManager::current(cx).colors;
            let color = if online {
                colors.success
            } else {
                colors.on_inverse_muted
            };
            let bounds = dot.scale(window.scale_factor());
            assert!(
                window
                    .painted_quads()
                    .iter()
                    .any(|q| q.bounds == bounds && q.background.as_solid() == Some(color)),
                "{id}"
            );
        });
    }
    click(w, "gamepad-device-1");
    assert!(w.debug_bounds("device-switcher-status-dot").is_none());
    snapshot.devices[0].connection = Connection::Missing;
    tx.try_send(Update::Gamepads(snapshot)).unwrap();
    w.run_until_parked();
    assert!(w.debug_bounds("device-switcher-status-dot").is_some());
    click(w, "device-switcher");
    assert!(w.debug_bounds("gamepad-device-1-status-dot").is_some());
}

#[gpui::test]
fn dualsense_battery_uses_the_mouse_layout_and_never_follows_another_device(cx: &mut TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let (_, w, mut mouse_commands) = setup_with_updates(cx, rx);
    w.simulate_resize(size(px(870.), px(610.)));
    w.run_until_parked();
    let meter = w.debug_bounds("battery").unwrap();
    click(w, "go-power");
    let power = w.debug_bounds("battery").unwrap();
    let mut snapshot = devices();
    snapshot.devices[0].battery = Some(Battery {
        level:   100,
        status:  ChargeStatus::Full,
        updated: 123,
    });
    tx.try_send(Update::Gamepads(snapshot.clone())).unwrap();
    click(w, "device-switcher");
    click(w, "gamepad-device-1");
    let pad_meter = w.debug_bounds("battery").unwrap();
    assert_eq!(pad_meter.size, meter.size);
    assert_eq!(pad_meter.left(), meter.left());
    let button = w.debug_bounds("go-power").unwrap();
    let battery_page = w.debug_bounds("电池").unwrap();
    assert!(w.debug_bounds("设备概览").unwrap().bottom() <= battery_page.top());
    assert!(battery_page.bottom() <= w.debug_bounds("手柄测试").unwrap().top());
    w.update(|window, _| assert_eq!(window.find_by_label("电量 100%，已充满，查看电池").bounds(), button));
    click(w, "go-power");
    assert_eq!(w.debug_bounds("battery"), Some(power));
    assert!(w.debug_bounds("无线休眠").is_none());
    assert!(w.debug_bounds("充满提醒").is_none());
    click(w, "device-switcher");
    click(w, "gamepad-device-2");
    assert!(w.debug_bounds("battery").is_none());
    click(w, "设备概览");
    assert!(w.debug_bounds("已连接").is_some());
    assert!(w.debug_bounds("go-power").is_none());
    click(w, "电池");
    click(w, "device-switcher");
    click(w, "gamepad-device-3");
    assert!(w.debug_bounds(XBOX).is_some());
    assert!(w.debug_bounds("电池").is_none());
    assert_eq!(w.debug_bounds("关联手柄").unwrap().origin, battery_page.origin);
    assert!(w.debug_bounds("关联手柄").unwrap().bottom() <= w.debug_bounds("手柄测试").unwrap().top());
    side_button(w, Back, "设备概览");
    assert!(w.debug_bounds("电池").is_some());
    click(w, "device-switcher");
    click(w, "gamepad-device-1");
    assert_eq!(w.debug_bounds("battery"), Some(power));
    snapshot.devices[0].connection = Connection::Missing;
    tx.try_send(Update::Gamepads(snapshot)).unwrap();
    w.run_until_parked();
    assert!(w.debug_bounds("battery").is_none());
    assert!(mouse_commands.try_recv().is_err());
}

#[gpui::test]
fn xbox_uses_the_shared_battery_page_and_only_displays_the_selected_devices_values(cx: &mut TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let (_, w, _) = setup_with_updates(cx, rx);
    w.simulate_resize(size(px(870.), px(610.)));
    w.run_until_parked();
    let overview = w.debug_bounds("battery").unwrap();
    click(w, "go-power");
    let page = w.debug_bounds("battery").unwrap();
    let mut snapshot = devices();
    for (i, level, status, firmware) in [
        (2, 70, ChargeStatus::Charging, "5.23.6.0"),
        (3, 100, ChargeStatus::Unknown, "5.17.3202.0"),
    ] {
        snapshot.devices[i].battery = Some(Battery {
            level,
            status,
            updated: 123,
        });
        snapshot.devices[i].firmware = Some(firmware.into());
    }
    tx.try_send(Update::Gamepads(snapshot.clone())).unwrap();
    for (id, info, label) in [
        (
            "gamepad-device-3",
            "USB · 有线连接 · 固件 v5.23.6.0",
            "电量 ≈70%，充电中，查看电池",
        ),
        (
            "gamepad-device-4",
            "蓝牙 · 无线连接 · 固件 v5.17.3202.0",
            "电量 100%，电量已满，查看电池",
        ),
    ] {
        click(w, "device-switcher");
        click(w, id);
        assert!(w.debug_bounds(info).is_some());
        assert!(w.debug_bounds("device-switcher-status-dot").is_none());
        assert_eq!(w.debug_bounds("battery").unwrap().size, overview.size);
        let button = w.debug_bounds("go-power").unwrap();
        w.update(|window, _| assert_eq!(window.find_by_label(label).bounds(), button));
        click(w, "go-power");
        assert_eq!(w.debug_bounds("battery"), Some(page));
        assert!(w.debug_bounds("无线休眠").is_none());
        click(w, "设备概览");
    }
    click(w, "电池");
    snapshot.devices[3].battery = None;
    tx.try_send(Update::Gamepads(snapshot)).unwrap();
    w.run_until_parked();
    assert!(w.debug_bounds("电池").is_none());
    assert!(w.debug_bounds("battery").is_none());
    assert!(w.debug_bounds("已连接").is_some());
    assert!(w.debug_bounds("蓝牙 · 无线连接 · 固件 v5.17.3202.0").is_some());
    click(w, "手柄测试");
    assert!(w.debug_bounds("手柄测试说明").is_some());
}

#[gpui::test]
fn an_oversized_product_name_keeps_the_logo_and_status_in_view(cx: &mut TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let (_, w, _) = setup_with_updates(cx, rx);
    w.simulate_resize(size(px(870.), px(610.)));
    let mut snapshot = devices();
    let name = "DualSense Wireless Controller 超长产品名称测试 \
                DualSense Wireless Controller 超长产品名称测试 \
                DualSense Wireless Controller 超长产品名称测试 \
                DualSense Wireless Controller 超长产品名称测试 \
                DualSense Wireless Controller 超长产品名称测试 \
                DualSense Wireless Controller 超长产品名称测试";
    snapshot.devices[1].product_name = Some(name.into());
    tx.try_send(Update::Gamepads(snapshot)).unwrap();
    click(w, "device-switcher");
    click(w, "gamepad-device-2");
    let title = w.debug_bounds(name).unwrap();
    let photo = w.debug_bounds("product-photo").unwrap();
    let status = w.debug_bounds("已连接").unwrap();
    assert!(photo.size.width > photo.size.height);
    assert_eq!(photo.left(), title.right() + px(24.));
    assert!(photo.top() > w.debug_bounds("ps5-wordmark").unwrap().top());
    assert!(photo.bottom() < status.bottom());
    assert!(status.bottom() < px(610.));
    assert!(title.bottom() > status.top());
    let position = title.origin + gpui::point(px(10.), px(10.));
    w.simulate_mouse_move(position, None, Default::default());
    w.simulate_event(gpui::ScrollEvent {
        position,
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), -title.size.height)),
        modifiers: Default::default(),
        touch_phase: gpui::TouchPhase::Moved,
        source: gpui::ScrollSource::Pointer,
    });
    w.run_until_parked();
    assert_eq!(w.debug_bounds("已连接"), Some(status));
    assert_eq!(w.debug_bounds("product-photo"), Some(photo));
    assert_eq!(
        w.debug_bounds("蓝牙 · 无线连接").unwrap().bottom(),
        status.top() - px(24.)
    );
    click(w, "自定义");
    assert!(w.debug_bounds("copy-default-name").unwrap().right() <= w.debug_bounds("custom-name").unwrap().right());
    click(w, "copy-default-name");
    w.update(|_, cx| assert_eq!(cx.read_from_clipboard().unwrap().text().as_deref(), Some(name)));
}

#[gpui::test]
fn overview_uses_the_reported_product_and_keeps_test_readings_out_of_the_overview(cx: &mut TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let (view, w, _) = setup_with_updates(cx, rx);
    w.update(|window, _| window.activate_window());
    let mut snapshot = devices();
    tx.try_send(Update::Gamepads(snapshot.clone())).unwrap();
    click(w, "device-switcher");
    click(w, "gamepad-device-1");
    for (width, height) in [(1200., 780.), (1044., 764.), (1040., 732.), (980., 700.), (870., 610.)] {
        w.simulate_resize(size(px(width), px(height)));
        w.run_until_parked();
        let photo = w.debug_bounds("product-photo").unwrap();
        let brand = w.debug_bounds("ps5-wordmark").unwrap();
        let name = w.debug_bounds(GENSHIN).unwrap();
        let transport = w.debug_bounds("USB · 有线连接").unwrap();
        let state = w.debug_bounds("已连接").unwrap();
        w.update(|window, _| {
            let scale = window.scale_factor();
            let card = window
                .painted_quads()
                .into_iter()
                .find(|q| {
                    q.bounds.contains(&brand.center().scale(scale))
                        && q.background.as_solid() == Some(gpui::rgb(0x111111).into())
                })
                .unwrap();
            let top = brand.top().scale(scale) - card.bounds.top();
            let bottom = card.bounds.bottom() - state.bottom().scale(scale);
            let inset = if width < 980. { 54. } else { 50.5 };
            assert_eq!(top, px(inset).scale(scale), "width={width}");
            assert!((card.bounds.center().y - photo.center().y.scale(scale)).0.abs() <= scale);
            assert!((top - bottom).0.abs() <= scale, "width={width}, {top:?} != {bottom:?}");
        });
        assert!(photo.size.width >= px(229.) && photo.size.width <= px(304.));
        assert!((photo.size.width / photo.size.height - 304. / 212.).abs() < 0.01);
        let area = w.debug_bounds("product-wordmark").unwrap();
        assert_eq!(brand.origin, area.origin);
        assert_eq!(brand.size.height, area.size.height);
        assert!((brand.size.width - px(65.5)).abs() <= px(0.5), "{brand:?}");
        assert_eq!(name.top(), area.bottom() + px(12.));
        assert!(name.size.height <= px(77.), "width={width} name={name:?}");
        assert_eq!(brand.left(), name.left());
        assert!((photo.left() - name.right() - px(24.)).abs() <= px(0.5));
        assert_eq!(transport.left(), name.left());
        assert_eq!(transport.top(), name.bottom() + px(8.));
        assert_eq!(transport.size.height, px(21.));
        assert_eq!(state.top(), transport.bottom() + px(24.));
        assert!(photo.bottom() <= px(height));
        assert!(w.debug_bounds("go-gamepad-test").is_none());
        assert!(w.debug_bounds("gamepad-rename").is_none());
        assert!(w.debug_bounds("gamepad-select-1").is_none());
        assert!(w.debug_bounds("gamepad-model-image").is_none());
        assert!(w.debug_bounds("手柄测试说明").is_none());
    }
    click(w, "手柄测试");
    assert!(w.debug_bounds("手柄测试说明").is_some());
    assert!(w.debug_bounds("product-photo").is_none());
    w.update(|_, cx| {
        view.update(cx, |ui, _| {
            ui.gamepads.readings.insert(1, Reading::default());
        })
    });
    side_button(w, Back, "设备概览");
    w.update(|_, cx| assert!(view.read(cx).gamepads.readings.is_empty()));
    assert!(w.debug_bounds(GENSHIN).is_some());
    side_button(w, Forward, "设备概览");
    assert!(w.debug_bounds("手柄测试说明").is_some());
    click(w, "设备概览");
    snapshot.devices[0].transport = Transport::Bluetooth;
    snapshot.devices[0].generation += 1;
    snapshot.devices[0].product_name = Some("Wireless Controller".into());
    tx.try_send(Update::Gamepads(snapshot.clone())).unwrap();
    w.run_until_parked();
    assert!(w.debug_bounds(GENSHIN).is_some());
    assert!(w.debug_bounds("ps5-wordmark").is_some());
    assert!(w.debug_bounds("蓝牙 · 无线连接").is_some());
    assert!(w.debug_bounds("USB · 有线连接").is_none());
    assert!(w.debug_bounds("gamepad-model-image").is_none());
    click(w, "device-switcher");
    click(w, "gamepad-device-2");
    assert!(w.debug_bounds("DualSense 无线控制器").is_some());
    assert!(w.debug_bounds("gamepad-model-image").is_some());
    snapshot.devices[1].color_code = Some("01".into());
    snapshot.devices[1].edition = Some("午夜黑".into());
    tx.try_send(Update::Gamepads(snapshot.clone())).unwrap();
    w.run_until_parked();
    assert!(w.debug_bounds("DualSense 无线控制器").is_some());
    assert!(w.debug_bounds("gamepad-model-image").is_none());
    let standard = w.debug_bounds("product-photo").unwrap();
    snapshot.devices[1].color_code = Some("ZK".into());
    snapshot.devices[1].edition = Some("《漫威金刚狼》艾德曼合金限定版".into());
    tx.try_send(Update::Gamepads(snapshot.clone())).unwrap();
    w.run_until_parked();
    let long_title = w.debug_bounds(WOLVERINE).unwrap();
    let photo = w.debug_bounds("product-photo").unwrap();
    let transport = w.debug_bounds("蓝牙 · 无线连接").unwrap();
    assert!(long_title.size.height > px(29.));
    assert_eq!(photo.left(), long_title.right() + px(24.));
    assert_eq!(transport.top(), long_title.bottom() + px(8.));
    assert_eq!(w.debug_bounds("已连接").unwrap().top(), transport.bottom() + px(24.));
    assert_eq!(photo.size, standard.size);
    assert_eq!(photo.left(), standard.left());
    assert!(w.debug_bounds("已连接").unwrap().bottom() <= px(610.));
    snapshot.devices[1].product_name = None;
    tx.try_send(Update::Gamepads(snapshot.clone())).unwrap();
    w.run_until_parked();
    assert!(w.debug_bounds(WOLVERINE).is_some());
    click(w, "device-switcher");
    click(w, "gamepad-device-4");
    assert!(w.debug_bounds(XBOX).is_some());
    assert!(w.debug_bounds("ps5-wordmark").is_none());
    for width in [870., 1280.] {
        w.simulate_resize(size(px(width), px(610.)));
        w.run_until_parked();
        let area = w.debug_bounds("product-wordmark").unwrap();
        let logo = w.debug_bounds("xbox-wordmark").unwrap();
        assert_eq!(logo.origin, area.origin);
        assert_eq!(logo.size.height, area.size.height);
        assert!((logo.size.width - area.size.height * (713.6 / 201.2)).abs() < px(1.));
        assert_eq!(area.size.height, px(14.));
        assert_eq!(w.debug_bounds(XBOX).unwrap().top(), area.bottom() + px(12.));
        let photo = w.debug_bounds("product-photo").unwrap();
        let label = w.debug_bounds("gamepad-model-image").unwrap();
        assert!(photo.size.width >= px(229.) && photo.size.height >= px(159.));
        assert!(label.top() >= photo.bottom());
        assert!(label.bottom() - photo.top() <= px(212.5));
    }
    assert_eq!(
        w.debug_bounds("已连接").unwrap().top(),
        w.debug_bounds("蓝牙 · 无线连接").unwrap().bottom() + px(24.)
    );
    snapshot.devices[3].connection = Connection::Missing;
    snapshot.devices[3].pid = 0;
    tx.try_send(Update::Gamepads(snapshot)).unwrap();
    w.run_until_parked();
    assert!(w.debug_bounds("已断开").is_some());
    assert!(w.debug_bounds("蓝牙 · 无线连接").is_none());
    assert!(w.debug_bounds(XBOX).is_some());
}

#[test]
fn artwork_tracks_the_model_and_color_independently_of_connection_and_local_name() {
    let mut pads = devices().devices;
    let (genshin, exact) = super::overview::picture(&pads[0]);
    assert!(exact);
    let (standard, exact) = super::overview::picture(&pads[1]);
    assert!(!exact);
    assert_ne!(standard.id(), genshin.id());
    pads[1].color_code = Some("ZE".into());
    assert!(std::sync::Arc::ptr_eq(&genshin, &super::overview::picture(&pads[1]).0));
    pads[1].color_code = Some("ZZ".into());
    assert_eq!(super::overview::picture(&pads[1]).0.id(), standard.id());
    let (series, exact) = super::overview::picture(&pads[2]);
    assert!(!exact);
    pads[3].color_code = Some("ZE".into());
    assert!(std::sync::Arc::ptr_eq(&series, &super::overview::picture(&pads[3]).0));
    for model in [Model::XboxElite2, Model::XboxOneS] {
        pads[3].model = model;
        assert_ne!(series.id(), super::overview::picture(&pads[3]).0.id());
    }
}

#[gpui::test]
fn all_controller_photos_decode_and_have_distinct_assets(cx: &mut TestAppContext) {
    let renderer = cx.update(|cx| cx.svg_renderer());
    let mut images = std::collections::BTreeSet::new();
    let mut pad = Gamepad::default();
    for code in
        "00 01 02 03 04 05 06 07 08 09 10 11 12 13 14 15 30 Z1 Z2 Z3 Z4 Z5 Z6 Z7 Z8 ZA ZB ZC ZD ZE ZF ZH ZI ZJ ZK ZM"
            .split_whitespace()
    {
        pad.color_code = Some(code.to_owned());
        let (image, exact) = super::overview::picture(&pad);
        assert!(exact && images.insert(image.id()), "{code}");
        image.to_image_data(renderer.clone()).unwrap();
    }
    for model in [Model::XboxSeries, Model::XboxOneS, Model::XboxElite2] {
        pad.model = model;
        pad.color_code = None;
        let (image, exact) = super::overview::picture(&pad);
        assert!(!exact && images.insert(image.id()), "{model:?}");
        image.to_image_data(renderer.clone()).unwrap();
    }
}

#[gpui::test]
fn gamepad_history_tracks_instances_and_skips_removed_devices(cx: &mut TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let (view, w, mut mouse) = setup_with_updates(cx, rx);
    w.simulate_resize(size(px(870.), px(610.)));
    let mut snapshot = devices();
    tx.try_send(Update::Gamepads(snapshot.clone())).unwrap();
    click(w, "device-switcher");
    click(w, "gamepad-device-4");
    click(w, "device-switcher");
    click(w, "gamepad-device-1");
    assert!(w.debug_bounds(GENSHIN).is_some());
    click(w, "device-switcher");
    click(w, "gamepad-device-2");
    assert!(w.debug_bounds("DualSense 无线控制器").is_some());
    assert!(w.debug_bounds(GENSHIN).is_none());
    side_button(w, Back, "设备概览");
    w.update(|_, cx| assert_eq!(view.read(cx).device, Device::Gamepad(1)));
    side_button(w, Forward, "设备概览");
    snapshot.devices.remove(0);
    tx.try_send(Update::Gamepads(snapshot)).unwrap();
    w.run_until_parked();
    w.update(|_, cx| assert_eq!(view.read(cx).device, Device::Gamepad(2)));
    side_button(w, Back, "设备概览");
    w.update(|_, cx| assert_eq!(view.read(cx).device, Device::Gamepad(4)));
    side_button(w, Back, "设备概览");
    w.update(|_, cx| assert_eq!(view.read(cx).device, Device::Mouse));
    assert!(mouse.try_recv().is_err());
}

#[gpui::test]
fn customization_coalesces_edits_across_gamepads_and_retries_after_failure(cx: &mut TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let (view, w, _) = setup_with_updates(cx, rx);
    let (send, mut commands) = mpsc::channel(8);
    w.update(|window, cx| {
        window.activate_window();
        view.update(cx, |ui, _| ui.gamepads.send = send);
    });
    let mut snapshot = devices();
    snapshot.devices[2].connection = Connection::Missing;
    tx.try_send(Update::Gamepads(snapshot.clone())).unwrap();
    click(w, "device-switcher");
    click(w, "gamepad-device-3");
    click(w, "自定义");
    click(w, "custom-name");
    w.simulate_input("客厅");
    let copy = w.debug_bounds("copy-default-name").unwrap();
    let label = w.debug_bounds("custom-default-name").unwrap();
    assert_eq!(copy.size.height, label.size.height);
    assert_eq!(copy.center().y, label.center().y);
    assert!(copy.right() < w.debug_bounds("custom-name").unwrap().center().x);
    click(w, "copy-default-name");
    w.update(|_, cx| assert_eq!(cx.read_from_clipboard().unwrap().text().as_deref(), Some(XBOX)));
    click(w, "device-switcher");
    click(w, "gamepad-device-1");
    let (13, GamepadCommand::Customize { id: 3, appearance }) = commands.try_recv().unwrap() else {
        panic!("应当自动保存离线的 Xbox 记录")
    };
    assert_eq!(appearance.alias.as_deref(), Some("客厅"));
    click(w, "copy-default-name");
    w.update(|_, cx| assert_eq!(cx.read_from_clipboard().unwrap().text().as_deref(), Some(GENSHIN)));
    click(w, "custom-name");
    w.simulate_input("书房");
    w.simulate_keystrokes("enter");
    assert!(commands.try_recv().is_err());
    snapshot.devices[2].name = "客厅".into();
    snapshot.devices[2].alias = appearance.alias;
    tx.try_send(Update::GamepadResult(snapshot.clone(), Ok("已保存".into())))
        .unwrap();
    w.run_until_parked();
    let (11, GamepadCommand::Customize { id: 1, appearance }) = commands.try_recv().unwrap() else {
        panic!("应当继续保存 DualSense 名称")
    };
    assert_eq!(appearance.alias.as_deref(), Some("书房"));
    w.simulate_input("手柄");
    w.executor().advance_clock(std::time::Duration::from_millis(400));
    w.run_until_parked();
    assert!(commands.try_recv().is_err());
    snapshot.devices[0].name = "书房".into();
    snapshot.devices[0].alias = appearance.alias;
    tx.try_send(Update::GamepadResult(snapshot.clone(), Ok("已保存".into())))
        .unwrap();
    w.run_until_parked();
    let (11, GamepadCommand::Customize { id: 1, appearance }) = commands.try_recv().unwrap() else {
        panic!("较早的保存回执不能丢掉后续输入")
    };
    assert_eq!(appearance.alias.as_deref(), Some("书房手柄"));
    w.update(|window, cx| assert!(!view.update(cx, |ui, cx| ui.request_close(window, cx))));
    tx.try_send(Update::GamepadResult(snapshot.clone(), Err("写入失败".into())))
        .unwrap();
    w.run_until_parked();
    click(w, "custom-name");
    w.simulate_keystrokes("enter");
    assert!(matches!(
        commands.try_recv(),
        Ok((11, GamepadCommand::Customize { id: 1, appearance: retry })) if retry == appearance
    ));
    snapshot.devices[0].name = "书房手柄".into();
    snapshot.devices[0].alias = appearance.alias;
    tx.try_send(Update::GamepadResult(snapshot, Ok("已保存".into())))
        .unwrap();
    click(w, "device-switcher");
    click(w, "gamepad-device-3");
    click(w, "设备概览");
    assert!(w.debug_bounds("客厅").is_some());
    assert!(w.debug_bounds("已断开").is_some());
    click(w, "自定义");
    assert!(w.debug_bounds("custom-save").is_none());
    assert!(w.debug_bounds("custom-cancel").is_none());
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn closing_waits_for_the_last_gamepad_image_change(cx: &mut TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let (view, w, _) = setup_with_updates(cx, rx);
    let (send, mut commands) = mpsc::channel(8);
    w.update(|_, cx| view.update(cx, |ui, _| ui.gamepads.send = send));
    let mut snapshot = devices();
    snapshot.devices[2].image = Some(device_core::DeviceImage {
        file:  format!("{}.png", "b".repeat(64)),
        cover: false,
    });
    tx.try_send(Update::Gamepads(snapshot.clone())).unwrap();
    click(w, "device-switcher");
    click(w, "gamepad-device-3");
    click(w, "自定义");
    click(w, "custom-fit-segment-1");
    click(w, "custom-fit-segment-0");
    let (13, GamepadCommand::Customize { id: 3, appearance }) = commands.try_recv().unwrap() else {
        panic!("应当保存裁切模式")
    };
    assert!(appearance.image.as_ref().unwrap().cover);
    assert!(commands.try_recv().is_err());
    w.update(|window, cx| assert!(!view.update(cx, |ui, cx| ui.request_close(window, cx))));
    let mut first = snapshot.clone();
    first.devices[2].image = appearance.image;
    tx.try_send(Update::GamepadResult(first, Ok("已保存".into()))).unwrap();
    w.run_until_parked();
    assert_eq!(w.windows().len(), 1);
    let (13, GamepadCommand::Customize { id: 3, appearance }) = commands.try_recv().unwrap() else {
        panic!("切回完整显示后应当继续保存")
    };
    assert_eq!(appearance.image, snapshot.devices[2].image);
    tx.try_send(Update::GamepadResult(snapshot, Ok("已保存".into())))
        .unwrap();
    w.run_until_parked();
    assert!(w.windows().is_empty());
}

#[gpui::test]
fn gamepad_pages_leave_refresh_in_the_device_menu_and_omit_the_name_editor(cx: &mut TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let (view, w, _mouse) = setup_with_updates(cx, rx);
    let (send, mut commands) = mpsc::channel(8);
    w.update(|_, cx| view.update(cx, |ui, _| ui.gamepads.send = send));
    let mut snapshot = devices();
    snapshot.devices[0].alias = Some("一号".into());
    snapshot.devices[0].name = "一号".into();
    tx.try_send(Update::Gamepads(snapshot)).unwrap();
    click(w, "device-switcher");
    click(w, "gamepad-device-1");
    for page in ["设备概览", "手柄测试"] {
        click(w, page);
        assert!(w.debug_bounds("gamepad-refresh").is_none());
        assert!(w.debug_bounds("gamepad-rename").is_none());
        assert_eq!(w.debug_bounds("一号").is_some(), page == "设备概览");
        assert_eq!(w.debug_bounds("titlebar-drag").unwrap().right(), px(1280. - 26.));
    }
    click(w, "device-switcher");
    click(w, "devices-refresh");
    assert!(matches!(commands.try_recv(), Ok((0, GamepadCommand::Refresh))));
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn readings_are_isolated_and_cleared_on_disconnect_focus_loss_and_exit(cx: &mut TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let (view, w, _) = setup_with_updates(cx, rx);
    w.simulate_resize(size(px(870.), px(610.)));
    w.update(|window, _| window.activate_window());
    let mut snapshot = devices();
    tx.try_send(Update::Gamepads(snapshot.clone())).unwrap();
    click(w, "device-switcher");
    click(w, "gamepad-device-2");
    click(w, "手柄测试");
    let frame = |buttons| Reading {
        input: Some(Input {
            supported: u32::MAX,
            buttons,
            left: [0.25, 0.5],
            right: [-0.75, -1.],
            triggers: [0.25, 0.75],
        }),
        ..Default::default()
    };
    w.update(|_, cx| {
        view.update(cx, |ui, cx| {
            ui.gamepads.readings.insert(1, frame(Key::East.bit()));
            ui.gamepads
                .readings
                .insert(2, frame(Key::South.bit() | Key::L3.bit() | Key::R2.bit()));
            cx.notify();
        });
    });
    w.run_until_parked();
    w.update(|window, _| assert!(window.is_window_active()));
    assert!(w.debug_bounds("gamepad-held-South").is_some());
    assert!(w.debug_bounds("gamepad-held-L3").is_some());
    assert!(w.debug_bounds("gamepad-held-R2").unwrap().bottom() <= px(610.));
    assert!(w.debug_bounds("gamepad-held-East").is_none());
    assert!(w.debug_bounds("gamepad-active-1").is_none());
    assert!(w.debug_bounds("gamepad-active-2").is_none());
    snapshot.devices[1].connection = Connection::Missing;
    tx.try_send(Update::Gamepads(snapshot)).unwrap();
    w.run_until_parked();
    assert!(w.debug_bounds("gamepad-held-South").is_none());
    w.update(|_, cx| {
        let ui = view.read(cx);
        assert_eq!(ui.device, Device::Gamepad(2));
        assert!(ui.gamepads.readings.contains_key(&1));
        assert!(!ui.gamepads.readings.contains_key(&2));
    });
    click(w, "device-switcher");
    click(w, "gamepad-device-1");
    let east = w.debug_bounds("gamepad-held-East").unwrap();
    let axes = ["gamepad-key-L3", "gamepad-key-R3", "gamepad-key-L2", "gamepad-key-R2"];
    let bounds = axes.map(|key| w.debug_bounds(key).unwrap());
    w.deactivate_window();
    w.run_until_parked();
    assert!(w.debug_bounds("gamepad-paused").is_some());
    assert!(w.debug_bounds("gamepad-held-East").is_none());
    assert_eq!(w.debug_bounds("gamepad-key-East"), Some(east));
    assert_eq!(axes.map(|key| w.debug_bounds(key).unwrap()), bounds);
    w.update(|window, cx| {
        assert!(view.read(cx).gamepads.readings.is_empty());
        window.activate_window();
    });
    w.run_until_parked();
    assert!(w.debug_bounds("gamepad-paused").is_none());
    assert_eq!(w.debug_bounds("gamepad-key-East"), Some(east));
    assert_eq!(axes.map(|key| w.debug_bounds(key).unwrap()), bounds);
    w.update(|_, cx| {
        view.update(cx, |ui, cx| {
            ui.gamepads.readings.insert(1, frame(Key::East.bit()));
            cx.notify();
        });
    });
    w.run_until_parked();
    assert_eq!(w.debug_bounds("gamepad-held-East"), Some(east));
    click(w, "device-switcher");
    click(w, "keyboard-device");
    w.update(|_, cx| {
        assert_eq!(view.read(cx).device, Device::Keyboard);
        assert!(view.read(cx).gamepads.readings.is_empty());
    });
}

#[gpui::test]
fn xbox_automatic_merge_keeps_the_selected_controller_in_view(cx: &mut TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let (view, w, _) = setup_with_updates(cx, rx);
    let mut snapshot = devices();
    tx.try_send(Update::Gamepads(snapshot.clone())).unwrap();
    click(w, "device-switcher");
    click(w, "gamepad-device-4");
    snapshot.devices.pop();
    snapshot.devices[2].linked = true;
    snapshot.devices[2].merged_from = Some(4);
    tx.try_send(Update::Gamepads(snapshot)).unwrap();
    w.run_until_parked();
    w.update(|_, cx| assert_eq!(view.read(cx).device, Device::Gamepad(3)));
    assert!(w.debug_bounds("手柄已断开").is_none());
}

#[gpui::test]
fn xbox_links_only_compatible_offline_records_and_keeps_the_target_selected(cx: &mut TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let (view, w, _) = setup_with_updates(cx, rx);
    w.simulate_resize(size(px(870.), px(610.)));
    let (send, mut commands) = mpsc::channel(8);
    w.update(|_, cx| view.update(cx, |ui, _| ui.gamepads.send = send));
    let mut snapshot = devices();
    snapshot.devices[1].connection = Connection::Missing;
    snapshot.devices[3].connection = Connection::Missing;
    snapshot.devices[3].name = format!("{XBOX} 2");
    snapshot.devices.push(Gamepad {
        id: 5,
        generation: 15,
        name: format!("{XBOX} 3"),
        ..snapshot.devices[3].clone()
    });
    tx.try_send(Update::Gamepads(snapshot.clone())).unwrap();
    click(w, "device-switcher");
    click(w, "gamepad-device-1");
    click(w, "手柄测试");
    assert!(w.debug_bounds("关联手柄").is_none());
    click(w, "device-switcher");
    click(w, "gamepad-device-3");
    assert!(w.debug_bounds("gamepad-link-4").is_none());
    assert!(w.debug_bounds("手柄测试说明").is_some());
    click(w, "关联手柄");
    assert!(w.debug_bounds("关联手柄说明").is_some());
    assert!(w.debug_bounds("手柄测试说明").is_none());
    assert!(w.debug_bounds("gamepad-key-East").is_none());
    assert!(w.debug_bounds("gamepad-link-2").is_none());
    let first = w.debug_bounds("gamepad-link-4").unwrap();
    let second = w.debug_bounds("gamepad-link-5").unwrap();
    assert!(first.bottom() < second.top());
    assert_eq!(first.right(), second.right());
    assert!(second.right() < px(870.) && second.bottom() < px(610.));
    click(w, "gamepad-link-4");
    assert!(matches!(
        commands.try_recv(),
        Ok((13, GamepadCommand::Link { id: 3, target: 4 }))
    ));
    click(w, "gamepad-link-5");
    assert!(commands.try_recv().is_err());
    snapshot.devices.remove(2);
    let target = &mut snapshot.devices[2];
    target.linked = true;
    target.connection = Connection::Online;
    target.transport = Transport::Usb;
    target.generation += 1;
    tx.try_send(Update::GamepadResult(snapshot, Ok("已关联".into())))
        .unwrap();
    w.run_until_parked();
    w.update(|_, cx| assert_eq!(view.read(cx).device, Device::Gamepad(4)));
    assert!(w.debug_bounds("gamepad-link-4").is_none());
    assert!(w.debug_bounds("gamepad-link-5").is_none());
    click(w, "手柄测试");
    assert!(w.debug_bounds("gamepad-unlink").is_none());
    click(w, "关联手柄");
    click(w, "gamepad-unlink");
    assert!(matches!(
        commands.try_recv(),
        Ok((15, GamepadCommand::Unlink { id: 4 }))
    ));
}

#[gpui::test]
fn xbox_link_page_follows_live_candidates_from_an_offline_record(cx: &mut TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let (view, w, _) = setup_with_updates(cx, rx);
    let (send, mut commands) = mpsc::channel(8);
    w.update(|_, cx| view.update(cx, |ui, _| ui.gamepads.send = send));
    let mut snapshot = devices();
    tx.try_send(Update::Gamepads(snapshot.clone())).unwrap();
    click(w, "device-switcher");
    click(w, "gamepad-device-4");
    click(w, "关联手柄");
    assert!(w.debug_bounds("gamepad-link-3").is_none());
    snapshot.devices[3].connection = Connection::Missing;
    for (temporary, linked, eligible) in [(true, false, false), (false, true, false), (false, false, true)] {
        snapshot.devices[2].temporary = temporary;
        snapshot.devices[2].linked = linked;
        tx.try_send(Update::Gamepads(snapshot.clone())).unwrap();
        w.run_until_parked();
        assert_eq!(w.debug_bounds("gamepad-link-3").is_some(), eligible);
    }
    click(w, "gamepad-link-3");
    assert!(matches!(
        commands.try_recv(),
        Ok((13, GamepadCommand::Link { id: 3, target: 4 }))
    ));
    click(w, "device-switcher");
    click(w, "gamepad-device-1");
    assert!(w.debug_bounds("关联手柄").is_none());
    assert!(w.debug_bounds(GENSHIN).is_some());
}
