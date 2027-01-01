use std::fs;
use std::path::Path;
use std::time::Duration;

use device_core::gamepad::{Gamepad, GamepadSnapshot, Model};
use nyui::gpui::test::TestQueryExt as _;
use nyui::gpui::{self, EntityInputHandler as _, TestAppContext, VisualTestContext, px, size};

use super::{Connection, Customizations, Device, DeviceImage, import_photo};
use crate::Update;
use crate::desktop::tests::{click, setup_with_updates};

fn check_preview(w: &mut VisualTestContext, inset: f32) {
    w.run_until_parked();
    let frame = w.debug_bounds("custom-preview").unwrap();
    let image = w.debug_bounds("custom-photo").unwrap();
    assert_eq!(image, frame.inset(px(inset)), "预览框 {frame:?}");
}

#[gpui::test]
fn default_photos_fit_the_preview_at_both_window_sizes(cx: &mut TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let (_, w, _) = setup_with_updates(cx, rx);
    tx.try_send(Update::Gamepads(GamepadSnapshot {
        devices: [Model::XboxSeries, Model::DualSense]
            .into_iter()
            .enumerate()
            .map(|(index, model)| Gamepad {
                id: index as u64 + 1,
                model,
                name: model.label().to_owned(),
                ..Default::default()
            })
            .collect(),
        error:   None,
    }))
    .unwrap();
    for device in [
        "gamepad-device-1",
        "gamepad-device-2",
        "keyboard-device",
        "current-device",
    ] {
        click(w, "device-switcher");
        click(w, device);
        click(w, "自定义");
        for (width, height) in [(1040., 732.), (870., 610.)] {
            w.simulate_resize(size(px(width), px(height)));
            check_preview(w, 19.);
        }
    }
}

#[gpui::test]
fn offline_names_save_after_typing_or_immediately_on_navigation_enter_and_close(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup_with_updates(cx, async_channel::unbounded().1);
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(".tmp")
        .join(format!("custom-ui-{}", std::process::id()));
    w.update(|window, cx| {
        window.activate_window();
        view.update(cx, |ui, cx| {
            ui.custom.dir = Some(dir.clone());
            ui.state.connection = Connection::Missing;
            cx.notify();
        });
    });
    w.simulate_resize(size(px(870.), px(610.)));
    click(w, "自定义");
    assert!(w.debug_bounds("custom-save").is_none());
    assert!(w.debug_bounds("custom-cancel").is_none());
    let name = w.debug_bounds("custom-name").unwrap();
    let preview = w.debug_bounds("custom-preview").unwrap();
    assert_eq!(name.left(), preview.left());
    assert!(preview.top() > name.bottom());
    let fit = w.debug_bounds("custom-fit").unwrap();
    let pick = w.debug_bounds("custom-pick").unwrap();
    assert_eq!(fit.left(), preview.left());
    assert_eq!(fit.center().y, pick.center().y);
    assert!(pick.bottom() <= px(610. - 32.));
    click(w, "自定义说明");
    assert!(w.debug_bounds("自定义说明-content").is_some());
    w.simulate_keystrokes("escape");
    click(w, "custom-name");
    w.simulate_input("画");
    w.executor().advance_clock(Duration::from_millis(200));
    w.simulate_input("图");
    w.executor().advance_clock(Duration::from_millis(200));
    w.run_until_parked();
    assert!(!dir.exists());
    let switcher = w.debug_bounds("device-switcher").unwrap();
    w.update(|window, _| assert_eq!(window.find_by_label("画图 · 未检测到接收器").bounds(), switcher));
    w.executor().advance_clock(Duration::from_millis(200));
    w.run_until_parked();
    assert_eq!(Customizations::load(&dir).unwrap().mouse.alias.as_deref(), Some("画图"));
    w.simulate_input("鼠");
    let input = w.update(|_, cx| view.read(cx).custom.name.as_ref().unwrap().input.clone());
    w.update(|window, cx| {
        input.update(cx, |state, cx| {
            state.replace_and_mark_text_in_range(None, "biao", Some(4..4), window, cx);
        })
    });
    w.executor().advance_clock(Duration::from_millis(400));
    w.run_until_parked();
    assert_eq!(
        Customizations::load(&dir).unwrap().mouse.alias.as_deref(),
        Some("画图鼠")
    );
    w.update(|window, cx| {
        input.update(cx, |state, cx| {
            state.replace_text_in_range(None, "标", window, cx);
        })
    });
    click(w, "device-switcher");
    click(w, "keyboard-device");
    assert_eq!(
        Customizations::load(&dir).unwrap().mouse.alias.as_deref(),
        Some("画图鼠标")
    );
    click(w, "自定义");
    click(w, "custom-name");
    w.simulate_input(&"键".repeat(33));
    w.executor().advance_clock(Duration::from_millis(400));
    w.run_until_parked();
    assert!(Customizations::load(&dir).unwrap().keyboard.alias.is_none());
    w.simulate_keystrokes("ctrl-a");
    w.simulate_input("  键盘一  ");
    w.simulate_keystrokes("enter");
    w.run_until_parked();
    let saved = Customizations::load(&dir).unwrap();
    assert_eq!(saved.keyboard.alias.as_deref(), Some("键盘一"));
    assert_eq!(saved.mouse.alias.as_deref(), Some("画图鼠标"));
    click(w, "device-switcher");
    click(w, "current-device");
    click(w, "custom-name");
    w.simulate_keystrokes("ctrl-a backspace");
    w.update(|window, cx| assert!(view.update(cx, |ui, cx| ui.request_close(window, cx))));
    let saved = Customizations::load(&dir).unwrap();
    assert!(saved.mouse.alias.is_none());
    assert_eq!(saved.keyboard.alias.as_deref(), Some("键盘一"));
    assert!(commands.try_recv().is_err());
    fs::remove_dir_all(dir).unwrap();
}

#[gpui::test]
fn picking_fitting_and_resetting_autosave_the_image_independently_of_invalid_names(cx: &mut TestAppContext) {
    let (view, w, _commands) = setup_with_updates(cx, async_channel::unbounded().1);
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(".tmp")
        .join(format!("custom-image-{}", std::process::id()));
    w.update(|_, cx| view.update(cx, |ui, _| ui.custom.dir = Some(dir.clone())));
    let file = Path::new("assets/phantom-w-tray.png");
    w.simulate_resize(size(px(1040.), px(732.)));
    click(w, "自定义");
    click(w, "custom-name");
    w.simulate_input("鼠标");
    w.simulate_keystrokes("enter ctrl-a");
    w.simulate_input(&"鼠".repeat(33));
    let photo = import_photo(file, &dir).unwrap();
    let target = dir.join(&photo);
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            let mut value = ui.appearance(Device::Mouse);
            value.image = Some(DeviceImage {
                file:  photo,
                cover: false,
            });
            ui.save_custom(Device::Mouse, value, window, cx);
        });
    });
    assert!(!Customizations::load(&dir).unwrap().mouse.image.unwrap().cover);
    check_preview(w, 19.);
    click(w, "custom-fit-segment-1");
    check_preview(w, 1.);
    let saved = Customizations::load(&dir).unwrap();
    assert!(saved.mouse.image.unwrap().cover);
    assert_eq!(fs::read(&target).unwrap(), fs::read(file).unwrap());
    assert!(image::open(target.with_extension("thumb.png")).unwrap().width() <= 84);
    click(w, "设备概览");
    assert!(w.debug_bounds("product-photo").is_some());
    click(w, "自定义");
    check_preview(w, 1.);
    click(w, "custom-fit-segment-0");
    check_preview(w, 19.);
    assert!(!Customizations::load(&dir).unwrap().mouse.image.unwrap().cover);
    click(w, "custom-reset");
    check_preview(w, 19.);
    let saved = Customizations::load(&dir).unwrap();
    assert!(saved.mouse.image.is_none());
    assert_eq!(saved.mouse.alias.as_deref(), Some("鼠标"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn select_images_by_content_and_reject_invalid_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(".tmp")
        .join(format!("custom-import-{}", std::process::id()));
    for (path, extension) in [
        ("assets/phantom-w-4.jpg", ".jpg"),
        ("assets/gamepads/xbox-series.webp", ".webp"),
        ("assets/nothing68-tray.png", ".png"),
    ] {
        let file = import_photo(Path::new(path), &dir).unwrap();
        assert!(file.ends_with(extension));
    }
    assert!(import_photo(Path::new("Cargo.toml"), &dir).is_err());
    fs::remove_dir_all(dir).unwrap();
}
