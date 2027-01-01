use std::collections::BTreeMap;
use std::time::Duration;

use device_core::gamepad::{Button as Key, Gamepad, GamepadSnapshot, Transport};
use periph::platform::gamepad::{Monitor, Reading};

use super::*;

pub(super) struct Gamepads {
    pub(super) snapshot: GamepadSnapshot,
    pub(super) pending: Option<GamepadCommand>,
    pub(super) renaming: bool,
    alias: Entity<InputState>,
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
    pub(super) fn new(
        send: mpsc::Sender<(u64, GamepadCommand)>,
        window: &mut Window,
        cx: &mut Context<Periph>,
    ) -> Self {
        let alias = cx.new(|cx| InputState::new(window, cx).placeholder("留空恢复默认名称"));
        cx.subscribe(&alias, |ui, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                ui.rename_gamepad(cx);
            }
        })
        .detach();
        Self {
            send,
            alias,
            pending: None,
            snapshot: GamepadSnapshot::default(),
            renaming: false,
            monitor: Monitor::default(),
            clock: None,
            readings: BTreeMap::new(),
        }
    }

    pub(super) fn get(&self, id: u64) -> Option<&Gamepad> {
        self.snapshot.devices.iter().find(|pad| pad.id == id)
    }

    pub(super) fn active(&self, id: u64) -> bool {
        self.readings
            .get(&id)
            .is_some_and(|r| r.pressed_at.is_some() || r.input.is_some_and(|input| input.buttons != 0))
    }

    pub(super) fn monitor(&mut self, enabled: bool, cx: &mut Context<Periph>) {
        let devices = &self.snapshot.devices;
        if !enabled || !devices.iter().any(|pad| pad.connection == Connection::Online) {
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
                        let mut next = pads.monitor.readings();
                        for reading in next.values_mut() {
                            reading
                                .pressed_at
                                .take_if(|t| t.elapsed() >= Duration::from_millis(250));
                        }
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
                    pads.renaming = false;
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
                (GamepadCommand::Rename { id, .. }, Ok(_)) if self.device == Device::Gamepad(id) => {
                    pads.renaming = false;
                },
                (GamepadCommand::Link { id, target }, Ok(_)) if self.device == Device::Gamepad(id) => {
                    self.device = Device::Gamepad(target);
                },
                _ => {},
            }
        }
        if matches!(self.device, Device::Gamepad(_)) {
            pads.monitor(window.is_window_active(), cx);
        }
    }

    fn rename_gamepad(&mut self, cx: &mut Context<Self>) {
        let Device::Gamepad(id) = self.device else { return };
        let pads = &mut self.gamepads;
        if pads.renaming
            && let Some(pad) = pads.get(id)
        {
            let name = pads.alias.read(cx).value().trim().to_owned();
            pads.submit(pad.generation, GamepadCommand::Rename { id, name }, cx);
        }
    }

    pub(super) fn gamepad_list(&self, cx: &Context<Self>) -> Div {
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let pads = &self.gamepads;
        let rows = pads.snapshot.devices.iter().map(|pad| {
            let id = pad.id;
            let active = pads.active(id);
            let selected = self.device == Device::Gamepad(id);
            let color = if active {
                c.success
            } else if selected {
                c.text
            } else {
                c.text_muted
            };
            gpui::base::Button::new(format!("gamepad-select-{id}"))
                .debug_selector(|| format!("gamepad-select-{id}"))
                .aria_selected(selected)
                .accessibility_label(format!("{} · {}", pad.name, status(pad)))
                .flex()
                .items_center()
                .rounded(theme.metrics.radius.sm)
                .gap(px(10.))
                .px(px(10.))
                .py(px(7.))
                .cursor_pointer()
                .when(selected, |el| el.bg(c.surface_muted))
                .when(!selected, |el| el.hover(|s| s.bg(c.surface)))
                .focus_visible(|s| s.shadow(theme.metrics.focus_ring(c.focus)))
                .child(IconSource::from(IconName::Gamepad2).render(px(17.), color))
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().text_color(color).child(pad.name.clone()))
                        .child(hint(status(pad), cx).text_size(px(11.))),
                )
                .when(active, |el| {
                    el.child(
                        div()
                            .debug_selector(|| format!("gamepad-active-{id}"))
                            .size(px(6.))
                            .rounded_full()
                            .bg(c.success),
                    )
                })
                .on_click(cx.listener(move |ui, _, window, cx| ui.navigate_to(&(Device::Gamepad(id), 0), window, cx)))
        });
        column()
            .flex_1()
            .min_h_0()
            .mx(px(12.))
            .pb(px(12.))
            .gap(px(8.))
            .child(hint("手柄", cx).pl(px(10.)))
            .child(
                ScrollArea::new("gamepad-list")
                    .flex_1()
                    .child(column().gap(px(4.)).children(rows)),
            )
    }

    fn gamepad_info(&self, pad: &Gamepad, cx: &Context<Self>) -> Div {
        let pads = &self.gamepads;
        let busy = pads.pending.is_some();
        let id = pad.id;
        let generation = pad.generation;
        let line = row().gap(px(8.)).min_h(px(32.));
        if pads.renaming {
            return line
                .child(
                    div()
                        .flex_1()
                        .child(TextInput::new(&pads.alias).surface(Surface::Inverse).disabled(busy)),
                )
                .child(
                    primary_button("gamepad-save", "保存")
                        .disabled(busy)
                        .on_click(cx.listener(|ui, _, _, cx| ui.rename_gamepad(cx))),
                )
                .child(
                    action_button("gamepad-cancel", "取消")
                        .disabled(busy)
                        .on_click(cx.listener(|ui, _, _, cx| {
                            ui.gamepads.renaming = false;
                            cx.notify();
                        })),
                );
        }
        let line = line
            .child(
                title(pad.name.clone(), cx)
                    .min_w_0()
                    .truncate()
                    .debug_selector(|| pad.name.clone()),
            )
            .when_some(pad.alias.as_ref().and(pad.edition.as_ref()), |el, edition| {
                el.child(
                    hint(edition.clone(), cx)
                        .flex_shrink_0()
                        .debug_selector(|| edition.clone()),
                )
            })
            .when(!pad.temporary, |el| {
                el.child(
                    Button::new("gamepad-rename")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Small)
                        .icon_only(IconName::Pencil, "修改本机名称")
                        .disabled(busy)
                        .on_click(cx.listener(move |ui, _, window, cx| {
                            let pads = &mut ui.gamepads;
                            let Some(current) = pads.get(id) else { return };
                            let name = current.alias.clone().unwrap_or_default();
                            pads.renaming = true;
                            pads.alias.update(cx, |input, cx| {
                                input.set_value(name, window, cx);
                                input.focus(window, cx);
                                input.select_all(window, cx);
                            });
                            cx.notify();
                        })),
                )
            })
            .child(div().flex_1())
            .when(pad.temporary, |el| el.child(hint("临时设备 · 身份待确认", cx)));
        if pad.linked {
            return line.child(action_button("gamepad-unlink", "解除关联").disabled(busy).on_click(
                cx.listener(move |ui, _, _, cx| ui.gamepads.submit(generation, GamepadCommand::Unlink { id }, cx)),
            ));
        }
        if pad.model.is_sony() || pad.temporary || pad.connection != Connection::Online {
            return line;
        }
        let mut targets = pads
            .snapshot
            .devices
            .iter()
            .filter(|target| {
                target.model == pad.model
                    && !target.temporary
                    && !target.linked
                    && target.connection == Connection::Missing
                    && matches!(
                        (pad.transport, target.transport),
                        (Transport::Usb, Transport::Bluetooth) | (Transport::Bluetooth, Transport::Usb)
                    )
            })
            .peekable();
        if targets.peek().is_none() {
            return line;
        }
        let mut menu = SelectMenu::single(
            "gamepad-link-menu",
            id,
            cx.listener(move |ui, &target, _, cx| {
                ui.gamepads.submit(generation, GamepadCommand::Link { id, target }, cx)
            }),
        )
        .title("关联到同一只手柄的离线记录");
        for target in targets {
            menu = menu.option(format!("gamepad-link-{}", target.id), target.name.clone(), target.id);
        }
        line.child(Select::new(action_button("gamepad-link", "关联手柄").disabled(busy), "关联手柄").menu(menu))
    }

    pub(super) fn gamepad_page(
        &self,
        id: u64,
        actions: &mut Option<AnyElement>,
        compact: bool,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let pads = &self.gamepads;
        let pad = pads.get(id);
        *actions = Some(
            row()
                .gap(px(12.))
                .when_some(pad, |el, pad| {
                    el.child(hint(format!("{} · {}", pad.model.label(), status(pad)), cx))
                })
                .child(
                    action_button("gamepad-refresh", "刷新")
                        .icon(IconName::RotateCw)
                        .disabled(pads.pending.is_some())
                        .on_click(cx.listener(|ui, _, _, cx| ui.gamepads.submit(0, GamepadCommand::Refresh, cx))),
                )
                .into_any_element(),
        );
        let page = column()
            .gap(CARD_GAP)
            .when_some(pads.snapshot.error.as_ref(), |el, error| {
                el.child(InlineNotice::new("gamepad-warning", error.clone()))
            });
        let Some(pad) = pad else {
            return page.child(EmptyState::new("手柄已断开").description("请重新连接手柄，或在左侧选择其他手柄。"));
        };
        let page = page
            .child(self.gamepad_info(pad, cx))
            .when_some(pad.error.as_ref(), |el, error| {
                el.child(InlineNotice::new("gamepad-notice", error.clone()))
            });
        let reading = pads.readings.get(&id);
        let Some(input) = reading.and_then(|r| r.input) else {
            let message = if pad.connection != Connection::Online {
                "请通过 USB 或蓝牙重新连接手柄"
            } else if !window.is_window_active() {
                "窗口失焦，已暂停检测"
            } else {
                reading.and_then(|r| r.error.as_deref()).unwrap_or("等待读取手柄输入")
            };
            return page.child(column().mt(px(60.)).child(EmptyState::new(message.to_owned())));
        };
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let mono = &theme.typography.mono_family;
        let small = compact || window.viewport_size().height < px(690.);
        let unit = px(if small { 34. } else { 42. });
        let cap = |key: Key| {
            let supported = input.supported & key.bit() != 0;
            let held = supported && input.buttons & key.bit() != 0;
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
                .when(held, |el| el.debug_selector(|| format!("gamepad-held-{key:?}")))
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
        let recent = reading.and_then(|r| r.last).map_or("—", |key| key.label(pad.model));
        let keys = section("按键").action(hint(format!("最近按下  {recent}"), cx)).child(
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
