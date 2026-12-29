use super::*;

impl Center {
    pub(super) fn refresh_button(&self, id: &'static str, cx: &Context<Self>) -> Button {
        Button::new(id)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Small)
            .icon_only(IconName::RefreshCw, "刷新设备状态")
            .disabled(self.pending)
            .on_click(cx.listener(|ui, _, _, cx| ui.submit(Command::Refresh, cx)))
    }

    fn device_row(&self, popup: bool, cx: &Context<Self>) -> impl IntoElement {
        let c = ThemeManager::current(cx).colors;
        let online = self.state.connection == Connection::Online;
        let name = self.device_name();
        let subtitle = if online { self.profile_label() } else { self.status() };
        let id = if popup { "current-device" } else { "device-switcher" };
        gpui::base::Button::new(id)
            .debug_selector(|| id.to_string())
            .accessibility_label(format!("{name} · {subtitle} · 电量 {}", self.battery()))
            .flex()
            .items_center()
            .w_full()
            .gap(px(10.))
            .py(px(9.))
            .px(px(10.))
            .cursor_pointer()
            .rounded(px(12.))
            .when(!popup, |el| el.bg(c.surface).border_1().border_color(c.rule))
            .hover(|el| el.bg(c.surface_hover))
            .focus_visible(|el| el.border_1().border_color(c.focus))
            .on_click(cx.listener(move |ui, _, window, cx| {
                ui.stop_recording(window, cx);
                ui.devices_open = !popup && !ui.devices_open;
                cx.notify()
            }))
            .child(
                img(self.thumbnail.clone())
                    .size(px(if popup { 24. } else { 28. }))
                    .flex_shrink_0()
                    .object_fit(ObjectFit::Contain),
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
                        row()
                            .gap(px(6.))
                            .when(online, |el| el.child(self.battery_icon(px(20.), c.success)))
                            .child(
                                hint(subtitle.to_owned(), cx)
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(11.))
                                    .line_height(px(14.)),
                            ),
                    ),
            )
            .child(
                if popup {
                    IconSource::from(IconName::Check).render(px(14.), c.success)
                } else {
                    IconSource::from(IconName::ChevronsUpDown).render(px(14.), c.text_muted)
                },
            )
    }

    pub(super) fn navigation(&self, compact: bool, cx: &Context<Self>) -> Div {
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let icons = [
            IconName::LayoutGrid,
            IconName::TrendingUp,
            IconName::Mouse,
            IconName::Crosshair,
            IconName::Sun,
            IconName::Code,
            IconName::List,
            IconName::BatteryMedium,
        ];
        let items = icons.into_iter().enumerate().map(|(i, icon)| {
            NavigationItem::new(PAGES[i], PAGES[i])
                .surface(Surface::Panel)
                .icon(icon)
                .on_select(cx.listener(move |ui, _, window, cx| ui.navigate(i, window, cx)))
        });
        let mark = div()
            .relative()
            .size(px(18.))
            .children([(2., 3., 1.), (10., 3., 0.45), (6., 11., 1.)].map(|(x, y, a)| {
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .size(px(5.))
                    .rounded(px(1.))
                    .bg(c.text.opacity(a))
            }));
        column()
            .w(px(if compact { 196. } else { 236. }))
            .h_full()
            .flex_shrink_0()
            .bg(c.inverse_footer)
            .border_r_1()
            .border_color(c.rule)
            .px(px(12.))
            .pt(px(16.))
            .pb(px(14.))
            .gap(px(14.))
            .child(
                row()
                    .px(px(6.))
                    .gap(px(9.))
                    .child(mark)
                    .child(title("外设中心", cx))
                    .child(div().flex_1())
                    .child(self.refresh_button("refresh", cx)),
            )
            .child(
                NavList::new("pages")
                    .active_key(Some(PAGES[self.page].into()))
                    .items(items),
            )
            .child(div().flex_1())
            .child(
                column()
                    .gap(px(8.))
                    .when(self.devices_open, |el| {
                        el.on_mouse_down_out(cx.listener(|ui, _, _, cx| {
                            ui.devices_open = false;
                            cx.notify()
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
                                .gap(px(5.))
                                .bg(c.surface_muted)
                                .border_color(c.border)
                                .child(
                                    row()
                                        .px(px(8.))
                                        .justify_between()
                                        .child(hint(
                                            if self.state.connection == Connection::Online {
                                                "已连接设备"
                                            } else {
                                                "设备状态"
                                            },
                                            cx,
                                        ))
                                        .child(self.refresh_button("devices-refresh", cx)),
                                )
                                .child(self.device_row(true, cx))
                                .child(Divider::new())
                                .child(
                                    row()
                                        .justify_between()
                                        .px(px(8.))
                                        .py(px(4.))
                                        .child(hint("登录自启", cx))
                                        .child(
                                            Toggle::switch("auto", "登录自启")
                                                .checked(self.state.autostart)
                                                .disabled(!self.connected || self.pending)
                                                .on_change(cx.listener(|ui, on: &bool, _, cx| {
                                                    ui.submit(Command::Autostart(*on), cx)
                                                })),
                                        ),
                                ),
                        )
                    })
                    .child(self.device_row(false, cx)),
            )
    }
}
