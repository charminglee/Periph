use std::fs;
use std::path::Path;

use device_core::gamepad::{Gamepad, GamepadSnapshot, Model};
use nyui::gpui::test::TestQueryExt as _;
use nyui::gpui::{self, TestAppContext, VisualTestContext, px, size};

use super::{Connection, Customizations, Device, DeviceImage, Photo};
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
fn offline_drafts_are_per_device_and_only_saved_on_request(cx: &mut TestAppContext) {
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
    w.simulate_input("  画图  ");
    w.run_until_parked();
    let switcher = w.debug_bounds("device-switcher").unwrap();
    w.update(|window, _| assert_eq!(window.find_by_label("画图 · 未检测到接收器").bounds(), switcher));
    click(w, "device-switcher");
    click(w, "keyboard-device");
    click(w, "自定义");
    click(w, "custom-name");
    w.simulate_input(&"键".repeat(33));
    click(w, "custom-save");
    assert!(!dir.exists());
    click(w, "custom-cancel");
    click(w, "custom-name");
    w.simulate_input("  键盘一  ");
    w.simulate_keystrokes("enter");
    w.run_until_parked();
    let saved = Customizations::load(&dir).unwrap();
    assert_eq!(saved.keyboard.alias.as_deref(), Some("键盘一"));
    assert!(saved.mouse.alias.is_none());
    click(w, "device-switcher");
    click(w, "current-device");
    click(w, "custom-save");
    let saved = Customizations::load(&dir).unwrap();
    assert_eq!(saved.mouse.alias.as_deref(), Some("画图"));
    assert_eq!(saved.keyboard.alias.as_deref(), Some("键盘一"));
    click(w, "custom-name");
    w.simulate_keystrokes("ctrl-a backspace");
    click(w, "custom-cancel");
    w.update(|_, cx| assert_eq!(view.read(cx).display_name(Device::Mouse, cx), "画图"));
    click(w, "custom-name");
    w.simulate_keystrokes("ctrl-a backspace");
    click(w, "custom-save");
    assert!(Customizations::load(&dir).unwrap().mouse.alias.is_none());
    assert!(commands.try_recv().is_err());
    fs::remove_dir_all(dir).unwrap();
}

#[gpui::test]
fn picking_canceling_fitting_and_resetting_use_a_managed_copy(cx: &mut TestAppContext) {
    let (view, w, _commands) = setup_with_updates(cx, async_channel::unbounded().1);
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(".tmp")
        .join(format!("custom-image-{}", std::process::id()));
    let file = Path::new("assets/phantom-w-tray.png");
    let photo = Photo::read(file).unwrap();
    let target = dir.join(&photo.file);
    let pick = |w: &mut VisualTestContext| {
        w.update(|_, cx| {
            view.update(cx, |ui, cx| {
                ui.custom.dir = Some(dir.clone());
                let draft = ui.custom.drafts.get_mut(&Device::Mouse).unwrap();
                draft.image = Some(DeviceImage {
                    file:  photo.file.clone(),
                    cover: false,
                });
                draft.picked = Some(Photo::read(file).unwrap());
                cx.notify();
            });
        });
    };
    w.simulate_resize(size(px(1040.), px(732.)));
    click(w, "自定义");
    pick(w);
    click(w, "custom-cancel");
    assert!(!target.exists());
    pick(w);
    check_preview(w, 19.);
    click(w, "custom-fit-segment-1");
    check_preview(w, 1.);
    click(w, "custom-save");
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
    click(w, "custom-cancel");
    check_preview(w, 1.);
    click(w, "custom-reset");
    check_preview(w, 19.);
    click(w, "custom-save");
    assert!(Customizations::load(&dir).unwrap().mouse.image.is_none());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn select_images_by_content_and_reject_invalid_files() {
    for (path, extension) in [
        ("assets/phantom-w-4.jpg", ".jpg"),
        ("assets/gamepads/xbox-series.webp", ".webp"),
        ("assets/nothing68-tray.png", ".png"),
    ] {
        let photo = Photo::read(Path::new(path)).unwrap();
        assert!(photo.file.ends_with(extension));
    }
    assert!(Photo::read(Path::new("Cargo.toml")).is_err());
}
