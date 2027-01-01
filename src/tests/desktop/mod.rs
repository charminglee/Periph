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

use super::{Device, Field, Periph, config};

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

pub(super) fn setup_with_updates(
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
        let periph = cx.new(|cx| Periph::new(send, updates, keyboard_send, mpsc::channel(8).0, window, cx));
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

pub(super) fn apply_programs(
    view: &Entity<Periph>,
    w: &mut VisualTestContext,
    commands: &mut mpsc::Receiver<(u64, Command)>,
    updates: &async_channel::Sender<crate::Update>,
) -> Vec<String> {
    use device_core::profiles::Edit;
    let mut state = w.update(|_, cx| view.read(cx).state.clone());
    let (generation, Command::Edit { revision, edit }) = commands.try_recv().unwrap() else {
        panic!("没有收到关联保存命令")
    };
    assert_eq!(generation, state.generation);
    assert_eq!(revision, state.library.revision);
    assert!(matches!(edit, Edit::Programs { id: 1, .. }));
    assert!(commands.try_recv().is_err());
    state.library = Arc::new(state.library.edited(edit, None).unwrap());
    let rules = state.library.profile(1).unwrap().programs.clone();
    updates
        .try_send(crate::Update::Result(
            state,
            Ok("已保存".into()),
            crate::RequestKind::Other,
        ))
        .unwrap();
    w.run_until_parked();
    rules
}

pub(super) fn click(w: &mut VisualTestContext, selector: &'static str) {
    w.run_until_parked();
    let bounds = w.debug_bounds(selector).unwrap_or_else(|| panic!("找不到 {selector}"));
    w.simulate_click(bounds.center(), Default::default());
    w.run_until_parked();
}

pub(super) fn side_button(w: &mut VisualTestContext, direction: gpui::NavigationDirection, selector: &'static str) {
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
            let page = if ui.device == Device::Keyboard {
                ui.keyboard.page
            } else {
                ui.page
            };
            assert_eq!((ui.device == Device::Keyboard, page), expected);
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
    w.update(|_, cx| assert_eq!(view.read(cx).device, Device::Keyboard));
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
    click(w, "电池");
    assert!(w.debug_bounds("reconnect").is_some());
}

#[gpui::test]
fn trajectory_records_only_inside_the_active_canvas_and_works_without_a_receiver(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    w.simulate_resize(size(px(870.), px(610.)));
    w.update(|window, cx| {
        window.activate_window();
        view.update(cx, |ui, cx| {
            ui.connected = false;
            ui.state = Snapshot::default();
            cx.notify();
        })
    });
    click(w, "鼠标测试");
    let board = w.debug_bounds("trajectory-canvas").unwrap();
    let distribution = w.debug_bounds("trajectory-distribution").unwrap();
    let prompt = w.debug_bounds("trajectory-empty").unwrap();
    let title = w.debug_bounds("page-title").unwrap();
    let help = w.debug_bounds("鼠标测试说明").unwrap();
    assert_eq!(help.left() - title.right(), px(4.));
    assert!((help.center().y - title.center().y).abs() <= px(1.));
    assert!(help.right() < w.debug_bounds("trajectory-pause").unwrap().left());
    assert!(board.top() > w.debug_bounds("trajectory-pause").unwrap().bottom());
    assert!(board.bottom() < px(610.) && board.size.height > px(420.), "{board:?}");
    assert_eq!(board.right() - distribution.right(), px(21.));
    assert_eq!(distribution.top() - board.top(), px(19.));
    assert!(distribution.bottom() < board.bottom());
    let heading = w.update(|window, _| {
        gpui::base::test_support::texts(window)
            .into_iter()
            .find(|text| text.text() == "采样间隔分布")
            .unwrap()
            .bounds()
    });
    assert_eq!(heading.origin - distribution.origin, gpui::point(px(21.), px(19.)));
    assert!(
        prompt.center().x + px(80.) < distribution.left(),
        "{prompt:?} {distribution:?}"
    );
    assert!(w.debug_bounds("trajectory-fullscreen").unwrap().right() <= px(852.));
    let outside = w.debug_bounds("设备概览").unwrap().center();
    w.simulate_mouse_move(outside, None, Default::default());
    assert!(w.debug_bounds("trajectory-empty").is_some());
    w.simulate_mouse_move(board.center(), None, Default::default());
    w.simulate_mouse_move(prompt.center(), None, Default::default());
    assert!(w.debug_bounds("trajectory-empty").is_none());
    w.simulate_keystrokes("space c");
    w.run_until_parked();
    assert!(w.debug_bounds("trajectory-paused").is_some());
    w.simulate_mouse_move(board.center(), None, Default::default());
    assert!(w.debug_bounds("trajectory-empty").is_some());
    click(w, "trajectory-pause");
    w.simulate_mouse_move(prompt.center(), None, Default::default());
    assert!(w.debug_bounds("trajectory-empty").is_none());
    click(w, "trajectory-clear");
    assert!(w.debug_bounds("trajectory-empty").is_some());
    click(w, "trajectory-range");
    click(w, "trajectory-ms-32");
    w.run_until_parked();
    assert!(w.debug_bounds("trajectory-range-menu-options").is_none());
    click(w, "device-switcher");
    w.simulate_keystrokes("escape space");
    w.run_until_parked();
    assert!(w.debug_bounds("keyboard-device").is_none());
    assert!(w.debug_bounds("trajectory-paused").is_some());
    assert!(commands.try_recv().is_err());
}

#[gpui::test]
fn trajectory_fullscreen_restores_navigation_and_keeps_history(cx: &mut TestAppContext) {
    let (_, w, mut commands) = setup(cx);
    click(w, "鼠标测试");
    let board = w.debug_bounds("trajectory-canvas").unwrap();
    w.simulate_keystrokes("f11");
    w.run_until_parked();
    w.update(|window, _| assert!(window.is_fullscreen()));
    assert!(w.debug_bounds("pages").is_none() && w.debug_bounds("window-close").is_none());
    let fullscreen = w.debug_bounds("trajectory-canvas").unwrap();
    assert!(fullscreen.left() < board.left() && fullscreen.top() < board.top());
    click(w, "鼠标测试说明");
    assert!(w.debug_bounds("鼠标测试说明-content").is_some());
    w.simulate_keystrokes("escape");
    w.run_until_parked();
    assert!(w.debug_bounds("鼠标测试说明-content").is_none());
    w.update(|window, _| assert!(window.is_fullscreen()));
    w.simulate_keystrokes("tab escape");
    w.run_until_parked();
    assert_eq!(w.debug_bounds("trajectory-canvas").unwrap(), board);
    assert!(w.debug_bounds("pages").is_some() && w.debug_bounds("window-close").is_some());
    click(w, "trajectory-fullscreen");
    side_button(w, Back, "trajectory-canvas");
    w.update(|window, _| assert!(!window.is_fullscreen()));
    assert!(w.debug_bounds("trajectory-canvas").is_none());
    side_button(w, Forward, "设备概览");
    assert_eq!(w.debug_bounds("trajectory-canvas").unwrap(), board);
    assert!(commands.try_recv().is_err());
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
