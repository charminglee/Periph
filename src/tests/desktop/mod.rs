use std::sync::Arc;

use device_core::lighting::{Effect, Lighting, Zone};
use device_core::profiles::{Library, Preset, Profile};
use device_core::{Command, Connection, Dpi, Readings, Setting, Snapshot, StageEdit, Stages};
use nyui::gpui::NavigationDirection::{Back, Forward};
use nyui::gpui::base::Root;
use nyui::gpui::test::TestWindowExt as _;
use nyui::gpui::{
    self,
    AppContext as _,
    Entity,
    KeyDownEvent,
    KeyUpEvent,
    Keystroke,
    TestAppContext,
    VisualTestContext,
    px,
    size,
};
use tokio::sync::mpsc;

use super::{Field, Periph, config};

mod buttons;
mod controls;
mod keyboard;
mod library;
mod lights;

fn online() -> Snapshot {
    let dpi = |value| Dpi { x: value, y: value };
    let values = Readings {
        battery: Some(84),
        charging: Some(false),
        dpi: Some(dpi(800)),
        stages: Some(Stages {
            active: 1,
            values: [400, 800, 1600, 3200, 6400].map(dpi).to_vec(),
        }),
        polling: Some(1000),
        free_spin: Some(false),
        smart: Some(true),
        acceleration: Some(true),
        smart_level: Some(3),
        acceleration_level: Some(2),
        brightness: Some(80),
        dimming: Some(device_core::Dimming::Half),
        sleep_minutes: Some(5),
        low_power: Some(20),
        ..Default::default()
    };
    let library = Library {
        revision: 5,
        manual: Some(1),
        profiles: vec![Profile {
            id:       1,
            name:     "默认桌面".to_owned(),
            programs: vec![],
            preset:   Preset {
                settings: values.settings(),
                ..Default::default()
            },
        }],
        ..Default::default()
    };
    Snapshot {
        generation: 3,
        model: "Basilisk V3 Pro 35K".into(),
        connection: Connection::Online,
        values,
        board: device_core::buttons::Board {
            active: Some(1),
            slots: vec![1],
            bindings: device_core::buttons::Button::ALL
                .into_iter()
                .map(|key| (key, key.standard()))
                .collect(),
            ..Default::default()
        },
        lighting: Some(Lighting::default()),
        library: library.into(),
        current_profile: Some(1),
        ..Default::default()
    }
}

fn setup(cx: &mut TestAppContext) -> (Entity<Periph>, &mut VisualTestContext, mpsc::Receiver<(u64, Command)>) {
    setup_with_updates(cx, async_channel::unbounded().1)
}

fn setup_with_updates(
    cx: &mut TestAppContext,
    updates: async_channel::Receiver<crate::Update>,
) -> (Entity<Periph>, &mut VisualTestContext, mpsc::Receiver<(u64, Command)>) {
    setup_with_devices(cx, updates, mpsc::channel(8).0)
}

fn setup_with_devices(
    cx: &mut TestAppContext,
    updates: async_channel::Receiver<crate::Update>,
    keyboard_send: mpsc::Sender<(u64, device_core::keyboard::KeyboardCommand)>,
) -> (Entity<Periph>, &mut VisualTestContext, mpsc::Receiver<(u64, Command)>) {
    cx.update(|cx| nyui::init(config(), cx).unwrap());
    let (send, commands) = mpsc::channel(8);
    let mut view = None;
    let (_, w) = cx.add_window_view(|window, cx| {
        let periph = cx.new(|cx| Periph::new(send, updates, keyboard_send, window, cx));
        view = Some(periph.clone());
        Root::new(periph, window, cx)
    });
    let view = view.unwrap();
    w.simulate_resize(size(px(1280.), px(1280.)));
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            ui.sync(online(), false, window, cx);
            cx.notify();
        })
    });
    w.run_until_parked();
    (view, w, commands)
}

fn click(w: &mut VisualTestContext, selector: &'static str) {
    w.run_until_parked();
    let bounds = w.debug_bounds(selector).unwrap_or_else(|| panic!("找不到 {selector}"));
    w.simulate_click(bounds.center(), Default::default());
    w.run_until_parked();
}

fn side_button(w: &mut VisualTestContext, direction: gpui::NavigationDirection, selector: &'static str) {
    let button = gpui::MouseButton::Navigate(direction);
    let position = w.debug_bounds(selector).unwrap().center();
    w.simulate_mouse_down(position, button, Default::default());
    w.simulate_mouse_up(position, button, Default::default());
    w.run_until_parked();
}

#[gpui::test]
fn side_buttons_follow_devices_and_pages_without_consuming_history_in_the_device_menu(cx: &mut TestAppContext) {
    let (send, mut keyboard) = mpsc::channel(8);
    let (view, w, mut mouse) = setup_with_devices(cx, async_channel::unbounded().1, send);
    let navigate = |w: &mut VisualTestContext, direction, expected| {
        side_button(w, direction, "设备概览");
        w.update(|_, cx| {
            let ui = view.read(cx);
            let page = if ui.keyboard.active { ui.keyboard.page } else { ui.page };
            assert_eq!((ui.keyboard.active, page), expected);
        });
    };
    click(w, "性能");
    click(w, "device-switcher");
    click(w, "keyboard-device");
    click(w, "参数");
    click(w, "device-switcher");
    click(w, "current-device");
    navigate(w, Back, (true, 1));
    click(w, "device-switcher");
    side_button(w, Forward, "设备概览");
    assert!(w.debug_bounds("keyboard-device").is_some());
    side_button(w, Back, "current-device");
    assert!(w.debug_bounds("keyboard-device").is_none());
    w.update(|_, cx| assert!(view.read(cx).keyboard.active));
    navigate(w, Forward, (false, 1));
    navigate(w, Back, (true, 1));
    navigate(w, Back, (true, 0));
    navigate(w, Back, (false, 1));
    click(w, "性能");
    navigate(w, Forward, (true, 0));
    click(w, "触发");
    navigate(w, Forward, (true, 2));
    navigate(w, Back, (true, 0));
    assert!(mouse.try_recv().is_err());
    assert!(keyboard.try_recv().is_err());
}

#[gpui::test]
fn side_buttons_wait_for_shortcut_recording_and_dismiss_confirmation_before_leaving(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    click(w, "按键映射");
    click(w, "record-shortcut");
    side_button(w, Back, "shortcut-recorder");
    side_button(w, Back, "设备概览");
    assert!(w.debug_bounds("shortcut-recorder").is_some());
    w.simulate_keystrokes("escape");
    w.run_until_parked();
    click(w, "配置文件");
    click(w, "overwrite");
    side_button(w, Forward, "library-edit-cancel");
    w.update(|window, cx| assert!(nyui::has_dialog(window, cx)));
    side_button(w, Back, "library-edit-cancel");
    w.update(|window, cx| {
        assert!(!nyui::has_dialog(window, cx));
        assert_eq!(view.read(cx).page, 6);
    });
    side_button(w, Back, "设备概览");
    w.update(|_, cx| assert_eq!(view.read(cx).page, 3));
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn device_menu_and_offline_recovery_work_at_minimum_size(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    w.simulate_resize(size(px(870.), px(610.)));
    click(w, "device-switcher");
    assert_eq!(
        w.debug_bounds("devices-refresh").unwrap().right(),
        w.debug_bounds("current-device").unwrap().right()
    );
    click(w, "auto");
    assert!(matches!(commands.try_recv(), Ok((3, Command::Autostart(true)))));
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            let mut missing = online();
            missing.connection = Connection::Missing;
            missing.generation += 1;
            ui.sync(missing, true, window, cx);
            cx.notify();
        })
    });
    click(w, "reconnect");
    assert!(matches!(commands.try_recv(), Ok((4, Command::Refresh))));
    w.update(|window, cx| {
        view.update(cx, |ui, cx| {
            ui.pending = false;
            ui.sync(ui.state.clone(), true, window, cx);
            cx.notify();
        })
    });
    click(w, "配置文件");
    assert!(w.debug_bounds("capture").is_some());
    click(w, "宏");
    click(w, "new-macro");
    assert!(w.debug_bounds("record").is_some());
    click(w, "电源");
    assert!(w.debug_bounds("reconnect").is_some());
}

#[gpui::test]
fn embedded_titlebar_keeps_controls_separate_from_page_actions(cx: &mut TestAppContext) {
    let (_, w, _) = setup(cx);
    w.simulate_resize(size(px(870.), px(610.)));
    click(w, "配置文件");
    let brand = w.debug_bounds("brand-drag").unwrap();
    assert!(w.debug_bounds("refresh").is_none());
    let drag = w.debug_bounds("titlebar-drag").unwrap();
    let first = w.debug_bounds("overwrite").unwrap();
    let last = w.debug_bounds("capture").unwrap();
    let min = w.debug_bounds("window-min").unwrap();
    let max = w.debug_bounds("window-max").unwrap();
    let close = w.debug_bounds("window-close").unwrap();
    assert!(brand.right() <= drag.left());
    assert!(drag.size.width >= px(120.) && drag.right() <= first.left());
    assert!(last.top() > close.bottom());
    assert_eq!(last.right(), px(852.));
    assert_eq!(min.size, size(px(46.), px(32.)));
    assert_eq!(min.right(), max.left());
    assert_eq!(max.right(), close.left());
    assert_eq!(close.right(), px(870.));
    assert_eq!(close.top(), px(0.));
    assert_eq!(brand.top(), close.top());
    assert_eq!(brand.bottom(), px(64.));
    assert_eq!(drag.top(), close.bottom());
    assert_eq!(drag.size.height, px(44.));
    assert_eq!(brand.bottom(), w.debug_bounds("设备概览").unwrap().top());
    click(w, "灯光");
    assert_eq!(close, w.debug_bounds("window-close").unwrap());
    w.simulate_resize(size(px(1040.), px(732.)));
    w.run_until_parked();
    let resized = w.debug_bounds("window-close").unwrap();
    assert_eq!(resized.right(), px(1040.));
    assert_eq!(resized.top(), px(0.));
    assert_eq!(resized.size, min.size);
    assert!(w.debug_bounds("灯光总开关").is_none());
}
