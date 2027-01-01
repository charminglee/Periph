mod overview;

use std::collections::BTreeMap;
use std::time::Duration;

use device_core::gamepad::{Button as Key, Gamepad, GamepadSnapshot, Transport};
pub(super) use overview::picture;
use periph::platform::gamepad::{Monitor, Reading};

use super::*;

pub(super) const PAGES: [&str; 5] = ["设备概览", BATTERY_TITLE, "关联手柄", "手柄测试", CUSTOM_TITLE];
pub(super) const BATTERY_PAGE: usize = 1;
pub(super) const LINK_PAGE: usize = 2;
pub(super) const TEST_PAGE: usize = 3;

pub(super) struct Gamepads {
    pub(super) page: usize,
    pub(super) snapshot: GamepadSnapshot,
    pub(super) pending: Option<GamepadCommand>,
    send: mpsc::Sender<(u64, GamepadCommand)>,
    monitor: Monitor,
    clock: Option<Task<()>>,
    readings: BTreeMap<u64, Reading>,
}

pub(super) fn status(pad: &Gamepad) -> &'static str {
    match pad.connection {
        Connection::Online => pad.transport.label(),
        Connection::Missing => "已断开",
        Connection::Unresponsive => "暂不可用",
    }
}

impl Gamepads {
    pub(super) fn new(send: mpsc::Sender<(u64, GamepadCommand)>) -> Self {
        Self {
            page: 0,
            send,
            pending: None,
            snapshot: GamepadSnapshot::default(),
            monitor: Monitor::default(),
            clock: None,
            readings: BTreeMap::new(),
        }
    }

    pub(super) fn get(&self, id: u64) -> Option<&Gamepad> {
        self.snapshot.devices.iter().find(|pad| pad.id == id)
    }

    pub(super) fn has_page(&self, id: u64, page: usize) -> bool {
        if page == LINK_PAGE {
            return self.get(id).is_some_and(|pad| !pad.model.is_sony());
        }
        if page == BATTERY_PAGE {
            return self.get(id).is_some_and(|pad| {
                pad.model.is_sony() || (pad.connection == Connection::Online && pad.battery.is_some())
            });
        }
        page < PAGES.len()
    }

    pub(super) fn monitor(&mut self, enabled: bool, cx: &mut Context<Periph>) {
        let devices = &self.snapshot.devices;
        if self.page != TEST_PAGE || !enabled || !devices.iter().any(|pad| pad.connection == Connection::Online) {
            self.clock = None;
            self.monitor.sync(&[]);
            self.readings.clear();
            return;
        }
        if cfg!(test) {
            return;
        }
        self.monitor.sync(devices);
        if self.clock.is_some() {
            return;
        }
        self.clock = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(16)).await;
                if this
                    .update(cx, |ui, cx| {
                        let pads = &mut ui.gamepads;
                        let next = pads.monitor.readings();
                        if pads.readings != next {
                            pads.readings = next;
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    pub(super) fn submit(&mut self, generation: u64, cmd: GamepadCommand, cx: &mut Context<Periph>) {
        if self.pending.is_some() {
            return;
        }
        if self.send.try_send((generation, cmd.clone())).is_ok() {
            self.pending = Some(cmd);
        } else {
            self.snapshot.error = Some("手柄后台忙，请刷新后重试".to_owned());
        }
        cx.notify();
    }
}

impl Periph {
    pub(super) fn sync_gamepads(
        &mut self,
        next: GamepadSnapshot,
        result: Option<Result<String, String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pads = &mut self.gamepads;
        let previous = std::mem::replace(&mut pads.snapshot, next);
        for before in &previous.devices {
            let changed = pads
                .get(before.id)
                .is_none_or(|pad| pad.generation != before.generation || pad.connection != before.connection);
            if changed {
                pads.readings.remove(&before.id);
                if self.device == Device::Gamepad(before.id) {
                    nyui::close_dialog(window, cx);
                }
            }
        }
        if let Some(result) = result
            && let Some(pending) = pads.pending.take()
        {
            match (pending, result) {
                (_, Err(error)) => {
                    nyui::show_toast(window, cx, move || {
                        Toast::new("gamepad-error", ToastKind::Error, error.clone())
                    });
                },
                (GamepadCommand::Link { id, target }, Ok(_)) if self.device == Device::Gamepad(id) => {
                    self.device = Device::Gamepad(target);
                },
                (GamepadCommand::Customize { id, .. }, Ok(message)) => {
                    self.custom.finish(Device::Gamepad(id), message, window, cx);
                },
                _ => {},
            }
        }
        if let Device::Gamepad(id) = self.device
            && let Some(merged) = pads.snapshot.devices.iter().find(|p| p.merged_from == Some(id))
        {
            self.device = Device::Gamepad(merged.id);
        }
        if let Device::Gamepad(id) = self.device {
            if !pads.has_page(id, pads.page) {
                pads.page = 0;
            }
            pads.monitor(window.is_window_active(), cx);
        }
    }

    fn gamepad_links(&self, pad: &Gamepad, cx: &Context<Self>) -> Div {
        let busy = self.gamepads.pending.is_some();
        let device_row = |device: &Gamepad| {
            let connection = if device.connection == Connection::Online {
                "已连接"
            } else {
                status(device)
            };
            let detail = format!("{} · {connection}", device.transport.label());
            row()
                .gap(CARD_GAP)
                .child(
                    self.device_photo(Device::Gamepad(device.id), true)
                        .w(px(66.))
                        .h(px(46.))
                        .flex_shrink_0(),
                )
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .gap(px(4.))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(device.name.clone()))
                        .child(hint(detail, cx)),
                )
        };
        if pad.linked {
            let id = pad.id;
            let generation = pad.generation;
            return column().child(section("USB 与蓝牙已关联").child(device_row(pad).child(
                action_button("gamepad-unlink", "解除关联").disabled(busy).on_click(
                    cx.listener(move |ui, _, _, cx| ui.gamepads.submit(generation, GamepadCommand::Unlink { id }, cx)),
                ),
            )));
        }

        let page = column().gap(CARD_GAP).child(section("当前手柄").child(device_row(pad)));
        let records = section("可关联的记录");
        if pad.temporary || pad.transport == Transport::Unknown || pad.connection == Connection::Unresponsive {
            return page.child(records.child(hint("暂时无法确认手柄身份，请重新连接后再试。", cx)));
        }
        let mut candidates = self
            .gamepads
            .snapshot
            .devices
            .iter()
            .filter_map(|other| {
                if other.model != pad.model
                    || other.temporary
                    || other.linked
                    || other.transport == pad.transport
                    || other.transport == Transport::Unknown
                {
                    return None;
                }
                let (online, offline) = match (&pad.connection, &other.connection) {
                    (Connection::Online, Connection::Missing) => (pad, other),
                    (Connection::Missing, Connection::Online) => (other, pad),
                    _ => return None,
                };
                let id = online.id;
                let generation = online.generation;
                let target = offline.id;
                Some(
                    device_row(other).child(
                        primary_button(format!("gamepad-link-{}", other.id), "关联")
                            .disabled(busy)
                            .on_click(cx.listener(move |ui, _, _, cx| {
                                ui.gamepads.submit(generation, GamepadCommand::Link { id, target }, cx)
                            })),
                    ),
                )
            })
            .peekable();
        if candidates.peek().is_none() {
            let message = if pad.transport == Transport::Usb {
                "暂无可关联的蓝牙记录。请用蓝牙连接同一只手柄。"
            } else {
                "暂无可关联的 USB 记录。请用 USB 数据线连接同一只手柄。"
            };
            return page.child(records.child(hint(message, cx)));
        }
        page.child(records.children(candidates))
    }

    pub(super) fn gamepad_page(&self, id: u64, compact: bool, window: &Window, cx: &Context<Self>) -> Div {
        let pads = &self.gamepads;
        let page = column()
            .gap(CARD_GAP)
            .when_some(pads.snapshot.error.as_ref(), |el, error| {
                el.child(InlineNotice::new("gamepad-warning", error.clone()))
            });
        let Some(pad) = pads.get(id) else {
            return page.child(
                EmptyState::new("手柄已断开").description("请重新连接手柄，或在左下角的设备菜单中选择其他手柄。"),
            );
        };
        let page = page.when_some(pad.error.as_ref(), |el, error| {
            el.child(InlineNotice::new("gamepad-notice", error.clone()))
        });
        if pads.page == 0 {
            return page.child(overview::gamepad_overview(self, pad, compact, cx));
        }
        if pads.page == BATTERY_PAGE {
            if let Some(battery) = BatteryView::gamepad(pad) {
                return page.child(battery.section(cx));
            }
            let message = match (&pad.connection, pad.transport) {
                (Connection::Missing, _) => "手柄已断开",
                (_, Transport::Bluetooth) if pad.model.is_sony() => {
                    "暂未读到电量，蓝牙简报不含电量信息。可通过 USB 连接查看。"
                },
                _ => "暂未读到电量，请稍后刷新设备状态。",
            };
            return page.child(section("电量").child(hint(message, cx)));
        }
        if pads.page == LINK_PAGE {
            return page.child(self.gamepad_links(pad, cx));
        }
        let active = window.is_window_active();
        let reading = pads.readings.get(&id).filter(|_| active);
        let error = if pad.connection != Connection::Online {
            Some("请通过 USB 或蓝牙重新连接手柄")
        } else {
            reading.and_then(|r| r.error.as_deref())
        };
        if let Some(message) = error {
            return page.child(column().mt(px(60.)).child(EmptyState::new(message.to_owned())));
        }
        let input = reading.and_then(|r| r.input);
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let mono = &theme.typography.mono_family;
        let small = compact || window.viewport_size().height < px(690.);
        let unit = px(if small { 34. } else { 42. });
        let cap = |key: Key| {
            let supported = input.is_none_or(|data| data.supported & key.bit() != 0);
            let held = supported && input.is_some_and(|data| data.buttons & key.bit() != 0);
            row()
                .justify_center()
                .h(px(28.))
                .w(px(66.))
                .rounded(theme.metrics.radius.sm)
                .border_1()
                .border_color(if held { c.accent } else { c.border })
                .bg(if held { c.accent } else { c.surface_muted })
                .text_color(if held { c.on_accent } else { c.text })
                .font_weight(FontWeight::MEDIUM)
                .when(!supported, |el| el.opacity(0.45).border_dashed())
                .debug_selector(|| {
                    if held {
                        format!("gamepad-held-{key:?}")
                    } else {
                        format!("gamepad-key-{key:?}")
                    }
                })
                .child(key.label(pad.model))
        };
        let diamond = |keys: [Key; 4], round: bool| {
            let offsets = [(1., 0.), (0., 1.), (2., 1.), (1., 2.)];
            div()
                .relative()
                .size(unit * 3.)
                .children(keys.into_iter().zip(offsets).map(|(key, (x, y))| {
                    cap(key)
                        .absolute()
                        .top(unit * y + px(2.))
                        .left(unit * x + px(2.))
                        .size(unit - px(4.))
                        .text_size(px(16.))
                        .when(round, |el| el.rounded_full())
                }))
        };
        let group = |keys: &[Key]| row().gap(px(8.)).children(keys.iter().copied().map(cap));
        let summary = if !active {
            hint("已暂停检测", cx).debug_selector(|| "gamepad-paused".to_owned())
        } else if input.is_none() {
            hint("等待读取手柄输入", cx)
        } else {
            let recent = reading.and_then(|r| r.last).map_or("—", |key| key.label(pad.model));
            hint(format!("最近按下  {recent}"), cx)
        };
        let keys = section("按键").action(summary).child(
            row()
                .justify_between()
                .px(if small { px(12.) } else { px(32.) })
                .child(diamond([Key::Up, Key::Left, Key::Right, Key::Down], false))
                .child(
                    column()
                        .items_center()
                        .gap(px(if small { 8. } else { 12. }))
                        .child(group(&[Key::L1, Key::R1]))
                        .child(group(&[Key::Select, Key::Home, Key::Start]))
                        .child(
                            if pad.model.is_sony() {
                                group(&[Key::Touch, Key::Mute])
                            } else {
                                group(&[Key::Share])
                            },
                        ),
                )
                .child(diamond([Key::North, Key::West, Key::East, Key::South], true)),
        );
        let input = input.unwrap_or_default();
        let sides = [
            ("左摇杆", input.left, Key::L3, Key::L2, input.triggers[0]),
            ("右摇杆", input.right, Key::R3, Key::R2, input.triggers[1]),
        ];
        let controls = sides.map(|(name, [x, y], click, trigger, travel)| {
            let plot = canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let center = bounds.center();
                    let diameter = bounds.size.width - px(12.);
                    let radius = diameter * 0.5;
                    let circle = Bounds::centered_at(center, size(diameter, diameter));
                    window.paint_quad(fill(circle, c.surface_muted).corner_radii(radius));
                    window.paint_quad(outline(circle, c.border, BorderStyle::default()).corner_radii(radius));
                    for line in [size(diameter, px(1.)), size(px(1.), diameter)] {
                        window.paint_quad(fill(Bounds::centered_at(center, line), c.border));
                    }
                    let pos = center + point(radius * x, radius * (-y));
                    for (r, color) in [(px(9.), c.accent.opacity(0.2)), (px(5.), c.accent)] {
                        window.paint_quad(fill(Bounds::centered_at(pos, size(r * 2., r * 2.)), color).corner_radii(r));
                    }
                },
            )
            .size(px(if small { 100. } else { 140. }));
            section(name)
                .flex_1()
                .action(cap(click).w(px(44.)))
                .child(
                    row()
                        .justify_center()
                        .gap(px(if small { 16. } else { 28. }))
                        .child(plot)
                        .child(
                            column()
                                .gap(px(8.))
                                .font_family(mono.clone())
                                .child(format!("X  {x:+.3}"))
                                .child(format!("Y  {y:+.3}")),
                        ),
                )
                .child(
                    row()
                        .gap(px(10.))
                        .child(cap(trigger).w(px(44.)))
                        .child(
                            div()
                                .flex_1()
                                .rounded_full()
                                .bg(c.surface_hover)
                                .child(div().h(px(6.)).rounded_full().w(relative(travel)).bg(c.accent)),
                        )
                        .child(
                            div()
                                .w(px(42.))
                                .text_right()
                                .font_family(mono.clone())
                                .child(format!("{:.0}%", travel * 100.)),
                        ),
                )
        });
        page.child(keys)
            .child(row().items_stretch().gap(CARD_GAP).children(controls))
    }
}

#[cfg(test)]
#[path = "../tests/desktop/gamepad.rs"]
mod tests;
