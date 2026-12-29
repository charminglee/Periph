use super::*;

const CAPTION_HEIGHT: Pixels = px(32.);
const HEADER_HEIGHT: Pixels = px(44.);

impl Center {
    pub(super) fn titlebar(window: &Window, cx: &App) -> Div {
        let c = ThemeManager::current(cx).colors;
        let (zoom, icon) = if window.is_maximized() {
            ("还原", "\u{E923}")
        } else {
            ("最大化", "\u{E922}")
        };
        let controls = [
            ("window-min", WindowControlArea::Min, "最小化", "\u{E921}"),
            ("window-max", WindowControlArea::Max, zoom, icon),
            ("window-close", WindowControlArea::Close, "关闭", "\u{E8BB}"),
        ]
        .map(|(id, area, label, glyph)| {
            let close = area == WindowControlArea::Close;
            row()
                .id(id)
                .debug_selector(|| id.to_owned())
                .role(Role::Button)
                .aria_label(label)
                .window_control_area(area)
                .flex_shrink_0()
                .w(px(46.))
                .h_full()
                .justify_center()
                .font_family("Segoe MDL2 Assets")
                .text_size(px(10.))
                .line_height(px(10.))
                .text_color(c.text_muted)
                .hover(|s| {
                    s.bg(if close { rgb(0xC42B1C).into() } else { c.surface_hover })
                        .text_color(c.text)
                })
                .active(|s| {
                    s.bg(if close { rgb(0x982118).into() } else { c.surface_pressed })
                        .text_color(c.text)
                })
                .child(glyph)
        });
        row()
            .absolute()
            .top_0()
            .right_0()
            .left_0()
            .h(CAPTION_HEIGHT)
            .child(div().h_full().flex_1().window_control_area(WindowControlArea::Drag))
            .children(controls)
    }

    pub(super) fn page_header(&self, actions: Option<AnyElement>, compact: bool, cx: &App) -> Div {
        let heading = ThemeManager::current(cx).typography.heading;
        let inset = px(if compact { 18. } else { 26. });
        row()
            .mt(CAPTION_HEIGHT)
            .h(HEADER_HEIGHT)
            .flex_shrink_0()
            .pr(inset)
            .child(
                row()
                    .debug_selector(|| "titlebar-drag".to_owned())
                    .window_control_area(WindowControlArea::Drag)
                    .h_full()
                    .flex_1()
                    .pl(inset)
                    .font_family(theme::DISPLAY)
                    .text_size(heading.size)
                    .line_height(heading.line_height)
                    .font_weight(heading.weight)
                    .child(PAGES[self.page]),
            )
            .children(actions)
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
            .gap(px(if popup { 9. } else { 10. }))
            .py(px(if popup { 8. } else { 9. }))
            .px(px(if popup { 9. } else { 10. }))
            .cursor_pointer()
            .rounded(px(if popup { 8. } else { 12. }))
            .when(!popup, |el| el.bg(c.surface).border_1().border_color(c.rule))
            .hover(move |el| {
                if popup {
                    el.bg(c.surface_hover)
                } else {
                    el.bg(c.surface_muted).border_color(c.border)
                }
            })
            .focus_visible(|el| el.border_1().border_color(c.focus))
            .on_click(cx.listener(move |ui, _, window, cx| {
                ui.stop_recording(window, cx);
                ui.devices_open = !popup && !ui.devices_open;
                cx.notify()
            }))
            .child(
                div()
                    .size(px(if popup { 24. } else { 28. }))
                    .rounded(px(7.))
                    .border_1()
                    .border_color(c.rule)
                    .p(px(2.))
                    .bg(rgb(0x111111))
                    .flex_shrink_0()
                    .child(img(self.thumbnail.clone()).size_full().object_fit(ObjectFit::Contain)),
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
                                    .text_color(c.on_inverse_muted)
                                    .text_size(px(11.))
                                    .line_height(px(14.)),
                            ),
                    ),
            )
            .child(
                if popup {
                    IconSource::from(IconName::Check).render(px(14.), c.success)
                } else {
                    IconSource::from(IconName::ChevronsUpDown).render(px(14.), c.on_inverse_muted)
                },
            )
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
        ];
        let items = icons.into_iter().enumerate().map(|(i, icon)| {
            let active = i == self.page;
            let label = PAGES[i];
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
            .w(px(if compact { 196. } else { 236. }))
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
                    .child(title("外设中心", cx).font_family(theme::DISPLAY)),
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
                column()
                    .mx(px(12.))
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
                                .gap(px(4.))
                                .rounded(px(12.))
                                .shadow(vec![
                                    BoxShadow::new(px(0.), px(12.), Hsla::from(rgb(0)).opacity(0.55))
                                        .blur_radius(px(32.)),
                                ])
                                .bg(rgb(0x161619))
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
                                        .child(
                                            Button::new("devices-refresh")
                                                .variant(ButtonVariant::Ghost)
                                                .size(ButtonSize::Small)
                                                .icon_only(IconName::RotateCw, "刷新设备状态")
                                                .token_override(ButtonOverride {
                                                    foreground: Some(c.text_muted),
                                                    ..Default::default()
                                                })
                                                .disabled(self.pending)
                                                .on_click(cx.listener(|ui, _, _, cx| ui.submit(Command::Refresh, cx))),
                                        ),
                                )
                                .child(self.device_row(true, cx))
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
                                            cx.listener(|ui, on: &bool, _, cx| ui.submit(Command::Autostart(*on), cx)),
                                        )),
                                ),
                        )
                    })
                    .child(self.device_row(false, cx)),
            )
    }
}
