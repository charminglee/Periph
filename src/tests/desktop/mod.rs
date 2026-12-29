use std::sync::Arc;

use device_core::lighting::{Effect, Lighting, Zone};
use device_core::profiles::{Library, Profile};
use device_core::{Command, Connection, Dpi, Readings, Setting, Snapshot, StageEdit, Stages};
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

use super::{Center, Field, config};

mod controls;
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
            preset:   Default::default(),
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

fn setup(cx: &mut TestAppContext) -> (Entity<Center>, &mut VisualTestContext, mpsc::Receiver<(u64, Command)>) {
    cx.update(|cx| nyui::init(config(), cx).unwrap());
    let (send, commands) = mpsc::channel(8);
    let mut view = None;
    let (_, w) = cx.add_window_view(|window, cx| {
        let center = cx.new(|cx| Center::new(send, async_channel::unbounded().1, window, cx));
        view = Some(center.clone());
        Root::new(center, window, cx)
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

#[gpui::test]
fn device_menu_and_offline_recovery_work_at_minimum_size(cx: &mut TestAppContext) {
    let (view, w, mut commands) = setup(cx);
    w.simulate_resize(size(px(870.), px(610.)));
    click(w, "device-switcher");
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
    click(w, "配置文件");
    assert!(w.debug_bounds("capture").is_some());
    click(w, "宏");
    assert!(w.debug_bounds("record").is_some());
    click(w, "电源");
    assert!(w.debug_bounds("reconnect").is_some());
}
