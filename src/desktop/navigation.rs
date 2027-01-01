use nyui::windows_shell::titlebar::TitleBar;
use periph::platform::window as placement;

use super::*;

const CAPTION_HEIGHT: Pixels = px(32.);
const HEADER_HEIGHT: Pixels = px(44.);

pub(super) fn page_inset(compact: bool) -> Pixels {
    px(if compact { 18. } else { 26. })
}

pub(super) fn sidebar_width(compact: bool) -> Pixels {
    px(if compact { 196. } else { 236. })
}

struct DeviceNameTip(SharedString);

impl Render for DeviceNameTip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ThemeManager::current(cx);
        let m = &theme.metrics;
        gpui::base::Tooltip::new("device-name-tip")
            .max_w(px(360.))
            .bg(theme.colors.inverse_surface)
            .rounded(m.radius.sm)
            .px(m.spacing.md)
            .py(m.spacing.xs)
            .child(
                hint(self.0.clone(), cx)
                    .debug_selector(|| "device-name-tip".to_owned())
                    .text_color(theme.colors.on_inverse),
            )
    }
}

impl Periph {
    pub(super) fn titlebar() -> Div {
        div().absolute().top_0().right_0().left_0().child(
            TitleBar::new("window")
                .height(CAPTION_HEIGHT)
                .standard_controls(|window, cx| {
                    placement::save(window, cx);
                    true
                }),
        )
    }

    pub(super) fn page_header(
        &self,
        actions: Option<AnyElement>,
        compact: bool,
        fullscreen: bool,
        cx: &Context<Self>,
    ) -> Div {
        let heading = ThemeManager::current(cx).typography.heading;
        let inset = page_inset(compact);
        let keyboard = &self.keyboard;
        let (editing, heading_text, input, pending) = match self.device {
            Device::Keyboard => (
                keyboard
                    .editing_macro
                    .filter(|_| keyboard.page == 5 && keyboard.online())
                    .map(u32::from),
                keyboard::PAGES[keyboard.page],
                Some(&keyboard.macro_name),
                keyboard.pending.is_some(),
            ),
            Device::Mouse => (
                self.editing_macro.filter(|_| self.page == 5 && self.connected),
                PAGES[self.page],
                Some(&self.macro_name),
                self.pending,
            ),
            Device::Gamepad(_) => (None, gamepad::PAGES[self.gamepads.page], None, false),
        };
        let help = if matches!(self.device, Device::Gamepad(_)) && self.gamepads.page == gamepad::TEST_PAGE {
            Some((
                "手柄测试说明",
                "仅在本页且窗口位于前台时读取输入。摇杆不做死区修正，灰色虚线表示当前连接无法读取该键。",
            ))
        } else if matches!(self.device, Device::Gamepad(_)) && self.gamepads.page == gamepad::LINK_PAGE {
            Some((
                "关联手柄说明",
                "Xbox Series X/S 会按序列号自动关联 USB 和蓝牙记录。未能自动识别时，可将在线手柄与同一只手柄的离线记录手动关联。解除关联后需手动重新关联。",
            ))
        } else if self.device == Device::Keyboard && keyboard.page == keyboard::TEST_PAGE {
            Some((
                "键盘测试说明",
                "仅显示当前窗口收到的按键。Fn 和部分系统快捷键可能无法检测。",
            ))
        } else if self.device == Device::Mouse && self.page == TRAJECTORY_PAGE {
            Some((
                "鼠标测试说明",
                "仅统计窗口收到的指针移动事件，忽略超过 500 ms 的间隔。系统调度也会影响结果。",
            ))
        } else {
            None
        };
        let name: SharedString = match editing.zip(input) {
            None => heading_text.into(),
            Some((0, _)) => "新建宏".into(),
            Some((id, input)) => {
                let name = input.read(cx).value();
                if name.trim().is_empty() {
                    "编辑宏".into()
                } else if self.device == Device::Keyboard && name.as_ref() != format!("M{id}") {
                    format!("M{id} · {name}").into()
                } else {
                    name
                }
            },
        };
        row()
            .mt(if fullscreen { px(10.) } else { CAPTION_HEIGHT })
            .mb(px(10.))
            .h(HEADER_HEIGHT)
            .flex_shrink_0()
            .pr(inset)
            .when(editing.is_some(), |el| {
                el.child(
                    div().pl(inset).child(
                        action_button("back-macros", "返回")
                            .icon(IconName::ChevronLeft)
                            .disabled(pending || self.recording.is_some())
                            .on_click(cx.listener(|ui, _, _, cx| {
                                if ui.device == Device::Keyboard {
                                    ui.keyboard.editing_macro = None;
                                } else {
                                    ui.editing_macro = None;
                                }
                                cx.notify();
                            })),
                    ),
                )
            })
            .child(
                row()
                    .debug_selector(|| "titlebar-drag".to_owned())
                    .when(!fullscreen, |el| el.window_control_area(WindowControlArea::Drag))
                    .h_full()
                    .flex_1()
                    .min_w_0()
                    .pl(if editing.is_some() { px(10.) } else { inset })
                    .gap(px(4.))
                    .child(
                        div()
                            .debug_selector(|| "page-title".to_owned())
                            .min_w_0()
                            .truncate()
                            .font_family(theme::DISPLAY)
                            .text_size(heading.size)
                            .line_height(heading.line_height)
                            .font_weight(heading.weight)
                            .child(name),
                    )
                    .when_some(help, |el, (label, text)| {
                        el.child(div().flex_shrink_0().occlude().child(title_help(label, text, cx)))
                    }),
            )
            .children(actions)
    }

    fn device_row(&self, popup: bool, device: Device, cx: &Context<Self>) -> impl IntoElement {
        let c = ThemeManager::current(cx).colors;
        let mouse_online = self.state.connection == Connection::Online;
        let selected = self.device == device;
        let (name, subtitle, image, online, level) = match device {
            Device::Keyboard => (
                vendor_atk::MODEL.to_owned(),
                self.keyboard.subtitle(),
                img(self.keyboard.thumbnail.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain)
                    .into_any_element(),
                self.keyboard.online(),
                None,
            ),
            Device::Mouse => (
                if self.state.model.is_empty() {
                    "Basilisk V3 Pro 35K".to_owned()
                } else {
                    self.device_name()
                },
                if mouse_online {
                    self.state.profile_label()
                } else {
                    self.status()
                },
                img(self.thumbnail.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain)
                    .into_any_element(),
                mouse_online,
                self.state.values.battery,
            ),
            Device::Gamepad(id) => {
                let pad = self.gamepads.get(id);
                (
                    pad.map_or_else(|| "手柄".to_owned(), |pad| pad.name.clone()),
                    pad.map_or("已断开", gamepad::status),
                    pad.map_or_else(
                        || {
                            IconSource::from(IconName::Gamepad2)
                                .render(px(17.), c.text_muted)
                                .into_any_element()
                        },
                        |pad| gamepad::thumbnail(pad).size_full().into_any_element(),
                    ),
                    pad.is_some_and(|p| p.connection == Connection::Online),
                    pad.and_then(|p| p.battery).map(|b| b.level),
                )
            },
        };
        let name = SharedString::from(name);
        let id = match (popup, device) {
            (false, _) => "device-switcher".to_owned(),
            (true, Device::Mouse) => "current-device".to_owned(),
            (true, Device::Keyboard) => "keyboard-device".to_owned(),
            (true, Device::Gamepad(id)) => format!("gamepad-device-{id}"),
        };
        let level = level.filter(|_| online);
        let indicator = match level {
            Some(level) => BatteryView::icon(level, px(20.), c.success).into_any_element(),
            None => div()
                .debug_selector(|| format!("{id}-status-dot"))
                .size(px(6.))
                .flex_shrink_0()
                .rounded_full()
                .bg(if online { c.success } else { c.on_inverse_muted })
                .into_any_element(),
        };
        let battery = level.map_or_else(String::new, |level| format!(" · 电量 {level}%"));
        let title = name.clone();
        gpui::base::Button::new(id.clone())
            .debug_selector(|| id)
            .accessibility_label(format!("{name} · {subtitle}{battery}"))
            .tooltip(move |_, cx| cx.new(|_| DeviceNameTip(title.clone())).into())
            .flex()
            .flex_shrink_0()
            .items_center()
            .w_full()
            .gap(px(if popup { 9. } else { 10. }))
            .py(px(if popup { 8. } else { 9. }))
            .px(px(if popup { 9. } else { 10. }))
            .cursor_pointer()
            .rounded(px(if popup { 8. } else { 12. }))
            .when(!popup, |el| el.bg(c.surface).border_1().border_color(c.rule))
            .when(popup && selected, |el| el.bg(c.surface_muted))
            .hover(move |el| {
                if popup {
                    el.bg(c.surface_hover)
                } else {
                    el.bg(c.surface_muted).border_color(c.border)
                }
            })
            .focus_visible(|el| el.border_1().border_color(c.focus))
            .on_click(cx.listener(move |ui, _, window, cx| {
                if popup {
                    let page = match device {
                        Device::Keyboard => ui.keyboard.page,
                        Device::Mouse => ui.page,
                        Device::Gamepad(_) => ui.gamepads.page,
                    };
                    ui.navigate_to(&(device, page), window, cx);
                } else {
                    ui.stop_recording(window, cx);
                    ui.key_tester.interrupt();
                    ui.trajectory.interrupt();
                    ui.devices_open = !ui.devices_open;
                    cx.notify();
                }
            }))
            .child(
                row()
                    .justify_center()
                    .size(px(if popup { 24. } else { 28. }))
                    .rounded(px(7.))
                    .border_1()
                    .border_color(c.rule)
                    .p(px(2.))
                    .bg(rgb(0x111111))
                    .flex_shrink_0()
                    .child(image),
            )
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .line_height(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(name),
                    )
                    .child(
                        row().gap(px(6.)).child(indicator).child(
                            hint(subtitle.to_owned(), cx)
                                .min_w_0()
                                .truncate()
                                .text_color(c.on_inverse_muted)
                                .text_size(px(11.))
                                .line_height(px(14.)),
                        ),
                    ),
            )
            .when(!popup || selected, |el| {
                el.child(
                    if popup {
                        IconSource::from(IconName::Check).render(px(14.), c.success)
                    } else {
                        IconSource::from(IconName::ChevronsUpDown).render(px(14.), c.on_inverse_muted)
                    },
                )
            })
    }

    pub(super) fn navigation(&self, compact: bool, cx: &Context<Self>) -> Div {
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let mark = div()
            .relative()
            .size(px(22.))
            .children([(4., 5., 1.), (12., 5., 0.45), (8., 12., 1.)].map(|(x, y, a)| {
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .size(px(4.5))
                    .rounded(px(1.))
                    .bg(c.text.opacity(a))
            }));
        let icons = [
            IconName::LayoutGrid,
            IconName::TrendingUp,
            IconName::Mouse,
            IconName::Crosshair,
            IconName::Sun,
            IconName::Code,
            IconName::List,
            IconName::Battery,
            IconName::MousePointer,
        ];
        let (pages, current): (&[&str], _) = match self.device {
            Device::Keyboard => (&keyboard::PAGES, self.keyboard.page),
            Device::Mouse => (&PAGES, self.page),
            Device::Gamepad(_) => (&gamepad::PAGES, self.gamepads.page),
        };
        let visible = pages.iter().enumerate().filter(|(i, _)| match self.device {
            Device::Gamepad(id) => self.gamepads.has_page(id, *i),
            _ => true,
        });
        let items = visible.map(|(i, &label)| {
            let active = i == current;
            let icon = match (self.device, i) {
                (Device::Keyboard, 1) => IconName::SlidersHorizontal,
                (Device::Keyboard, 2) => IconName::ArrowUpDown,
                (Device::Keyboard, keyboard::TEST_PAGE) => IconName::Keyboard,
                (Device::Gamepad(_), gamepad::TEST_PAGE) => IconName::Gamepad2,
                (Device::Gamepad(_), gamepad::BATTERY_PAGE) => IconName::Battery,
                (Device::Gamepad(_), gamepad::LINK_PAGE) => IconName::Link,
                _ => icons[i],
            };
            gpui::base::Button::new(label)
                .debug_selector(|| label.to_owned())
                .accessibility_label(label)
                .aria_selected(active)
                .selected(active)
                .h(theme.metrics.nav_item_height)
                .w_full()
                .justify_start()
                .gap(px(10.))
                .px(px(10.))
                .rounded(theme.metrics.radius.sm)
                .font_weight(FontWeight::NORMAL)
                .text_color(if active { c.text } else { c.text_muted })
                .when(active, |el| el.bg(c.surface_muted))
                .when(!active, |el| {
                    el.hover(|s| s.bg(c.text.opacity(0.04)).text_color(c.text))
                })
                .focus_visible(|s| s.shadow(theme.metrics.focus_ring(c.focus)))
                .cursor_pointer()
                .child(IconSource::from(icon).render(
                    theme.metrics.icon_size,
                    if active { c.text } else { c.on_inverse_muted },
                ))
                .child(label)
                .on_click(cx.listener(move |ui, _, window, cx| ui.navigate(i, window, cx)))
        });
        column()
            .w(sidebar_width(compact))
            .h_full()
            .flex_shrink_0()
            .bg(c.inverse_footer)
            .border_r_1()
            .border_color(c.rule)
            .pb(px(14.))
            .child(
                row()
                    .debug_selector(|| "brand-drag".to_owned())
                    .window_control_area(WindowControlArea::Drag)
                    .h(px(64.))
                    .flex_shrink_0()
                    .pl(px(18.))
                    .gap(px(9.))
                    .child(mark)
                    .child(title("Periph", cx).font_family(theme::DISPLAY)),
            )
            .child(
                column()
                    .debug_selector(|| "pages".to_string())
                    .mx(px(12.))
                    .gap(px(2.))
                    .children(items),
            )
            .child(div().flex_1())
            .child(
                div().relative().mx(px(12.)).h(px(60.)).flex_shrink_0().child(
                    column()
                        .absolute()
                        .bottom_0()
                        .w_full()
                        .occlude()
                        .gap(px(8.))
                        .when(self.devices_open, |el| {
                            el.on_mouse_down_out(cx.listener(|ui, event: &MouseDownEvent, _, cx| {
                                if !matches!(event.button, MouseButton::Navigate(_)) {
                                    ui.devices_open = false;
                                    cx.notify();
                                }
                            }))
                            .on_key_down(cx.listener(|ui, event: &KeyDownEvent, _, cx| {
                                if event.keystroke.key == "escape" {
                                    ui.devices_open = false;
                                    cx.notify()
                                }
                            }))
                            .child(
                                Card::new()
                                    .p(px(6.))
                                    .gap(px(4.))
                                    .rounded(px(12.))
                                    .shadow(vec![
                                        BoxShadow::new(px(0.), px(12.), Hsla::from(rgb(0)).opacity(0.55))
                                            .blur_radius(px(32.)),
                                    ])
                                    .bg(rgb(0x161619))
                                    .border_color(c.border)
                                    .child(
                                        row().pl(px(8.)).justify_between().child(hint("设备状态", cx)).child(
                                            Button::new("devices-refresh")
                                                .variant(ButtonVariant::Ghost)
                                                .size(ButtonSize::Small)
                                                .icon_only(IconName::RotateCw, "刷新设备状态")
                                                .token_override(ButtonOverride {
                                                    foreground: Some(c.text_muted),
                                                    ..Default::default()
                                                })
                                                .disabled(
                                                    self.pending
                                                        || self.keyboard.pending.is_some()
                                                        || self.gamepads.pending.is_some(),
                                                )
                                                .on_click(cx.listener(|ui, _, _, cx| ui.refresh_devices(cx))),
                                        ),
                                    )
                                    .child(
                                        column()
                                            .id("device-rows")
                                            .gap(px(4.))
                                            .max_h(px(340.))
                                            .overflow_y_scroll()
                                            .child(self.device_row(true, Device::Mouse, cx))
                                            .child(self.device_row(true, Device::Keyboard, cx))
                                            .children(
                                                self.gamepads
                                                    .snapshot
                                                    .devices
                                                    .iter()
                                                    .map(|pad| self.device_row(true, Device::Gamepad(pad.id), cx)),
                                            ),
                                    )
                                    .when_some(self.gamepads.snapshot.error.as_ref(), |el, error| {
                                        el.child(hint(error.clone(), cx).px(px(8.)).truncate().text_color(c.danger))
                                    })
                                    .child(Divider::new())
                                    .child(
                                        row()
                                            .justify_between()
                                            .px(px(8.))
                                            .py(px(4.))
                                            .child(hint("登录自启", cx))
                                            .child(switch(
                                                "auto",
                                                "登录自启",
                                                self.state.autostart,
                                                !self.connected || self.pending,
                                                cx.listener(|ui, on: &bool, _, cx| {
                                                    ui.submit(Command::Autostart(*on), cx)
                                                }),
                                            )),
                                    ),
                            )
                        })
                        .child(self.device_row(false, self.device, cx)),
                ),
            )
    }
}
