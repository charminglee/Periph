use device_core::profiles::Edit;

use super::*;

impl Center {
    pub(super) fn overview(&self, compact: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let mono = theme.typography.mono_family.clone();
        let v = &self.state.values;
        let battery = f32::from(v.battery.unwrap_or_default().min(100));
        let charging = match v.charging {
            Some(true) => "充电中",
            Some(false) => "未充电",
            None => "充电状态未知",
        };
        let model_size = if compact {
            24.
        } else if window.viewport_size().width < px(1040.) {
            27.
        } else {
            32.
        };
        let hero = Card::new()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(24.))
            .bg(rgb(0x111111))
            .min_h(px(256.))
            .px(px(if compact { 24. } else { 34. }))
            .py(px(26.))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .items_start()
                    .child(
                        hint("RAZER", cx)
                            .font_family(mono.clone())
                            .line_height(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c.success),
                    )
                    .child(
                        div()
                            .mt(px(10.))
                            .mb(px(8.))
                            .font_family(theme::DISPLAY)
                            .text_size(px(model_size))
                            .line_height(relative(1.2))
                            .font_weight(FontWeight::BOLD)
                            .child(self.device_name()),
                    )
                    .child(
                        hint(
                            if self.state.idle {
                                "HyperSpeed · 等待唤醒"
                            } else {
                                "HyperSpeed · 2.4 GHz"
                            },
                            cx,
                        )
                        .font_family(mono.clone())
                        .text_size(px(14.))
                        .line_height(px(21.)),
                    )
                    .child(
                        gpui::base::Button::new("go-power")
                            .accessibility_label(format!("电量 {}，{charging}，查看电源设置", self.battery()))
                            .debug_selector(|| "go-power".to_string())
                            .flex()
                            .flex_col()
                            .items_start()
                            .w_full()
                            .max_w(px(280.))
                            .mt(px(28.))
                            .gap(px(10.))
                            .cursor_pointer()
                            .rounded(px(8.))
                            .focus_visible(|el| el.shadow(theme.metrics.focus_ring(c.focus)))
                            .on_click(cx.listener(|ui, _, window, cx| ui.navigate(7, window, cx)))
                            .child(
                                row()
                                    .gap(px(9.))
                                    .child(self.battery_icon(px(24.), c.success))
                                    .child(
                                        div()
                                            .font_family(mono.clone())
                                            .text_size(px(18.))
                                            .line_height(px(27.))
                                            .font_weight(FontWeight::BOLD)
                                            .child(self.battery()),
                                    )
                                    .child(div().text_color(c.on_inverse_muted).child(charging)),
                            )
                            .child(
                                gpui::base::Progress::new("battery")
                                    .debug_selector(|| "battery".to_owned())
                                    .accessibility_label("电量")
                                    .value(battery)
                                    .w_full()
                                    .h(px(5.))
                                    .rounded_full()
                                    .bg(rgb(0x232327))
                                    .child(div().w(relative(battery / 100.)).h_full().rounded_full().bg(c.success)),
                            ),
                    ),
            )
            .child(
                img(self.mouse.clone())
                    .flex_shrink_0()
                    .mx(px(10.))
                    .size(px(if compact { 194. } else { 240. }))
                    .object_fit(ObjectFit::Cover),
            );

        let mut polling = row().id("polling");
        if let Some(hz) = v.polling {
            let selected = POLLING_RATES.iter().position(|&rate| rate == hz);
            let buttons = POLLING_RATES
                .into_iter()
                .enumerate()
                .map(|(index, rate)| {
                    let active = hz == rate;
                    let id = format!("polling-segment-{index}");
                    pill(id, format!("{rate} Hz"), active, self.pending, cx)
                        .font_family(mono.clone())
                        .tab_stop(index == selected.unwrap_or_default())
                        .on_click(cx.listener(move |ui, _, _, cx| {
                            cx.stop_propagation();
                            if !active {
                                ui.submit(Command::Apply(Setting::Polling(rate)), cx);
                            }
                        }))
                })
                .collect::<Vec<_>>();
            polling = choice_group("polling", "轮询率", buttons, window, cx);
        }
        let profiles = &self.state.library.profiles;
        let selected = profiles.iter().position(|p| Some(p.id) == self.state.current_profile);
        let buttons = profiles
            .iter()
            .enumerate()
            .map(|(index, profile)| {
                let active = selected == Some(index);
                let id = format!("overview-profile-segment-{index}");
                let profile_id = profile.id;
                pill(id, profile.name.clone(), active, self.pending, cx)
                    .tab_stop(index == selected.unwrap_or_default())
                    .on_click(cx.listener(move |ui, _, _, cx| {
                        cx.stop_propagation();
                        if !active {
                            ui.edit(Edit::Activate(profile_id), cx);
                        }
                    }))
            })
            .collect::<Vec<_>>();
        let profile = choice_group("overview-profile", "切换配置", buttons, window, cx);
        let detail = |text| hint(text, cx).font_family(mono.clone()).text_color(c.on_inverse_muted);
        let metric = |id: &'static str,
                      page,
                      label: &'static str,
                      value: String,
                      unit: Option<Div>,
                      extra: Option<Div>,
                      controls: AnyElement| {
            column()
                .id(id)
                .debug_selector(|| id.to_owned())
                .role(Role::Button)
                .aria_label(label)
                .tab_index(0)
                .cursor_pointer()
                .rounded(theme.metrics.radius.lg)
                .bg(c.surface)
                .border_1()
                .border_color(c.rule)
                .hover(|el| el.border_color(c.border).bg(rgb(0x151518)))
                .focus_visible(|el| el.shadow(theme.metrics.focus_ring(c.focus)))
                .on_click(cx.listener(move |ui, _, window, cx| ui.navigate(page, window, cx)))
                .px(px(22.))
                .py(px(18.))
                .gap(px(10.))
                .child(
                    row()
                        .justify_between()
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(c.text_muted)
                                .child(label),
                        )
                        .children(extra),
                )
                .child(
                    row()
                        .flex_wrap()
                        .justify_between()
                        .gap(px(16.))
                        .child(
                            row()
                                .min_w_0()
                                .max_w_full()
                                .items_baseline()
                                .gap(px(10.))
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .font_family(theme::DISPLAY)
                                        .text_size(px(if id == "go-profiles" { 24. } else { 26. }))
                                        .line_height(relative(1.1))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(value),
                                )
                                .children(unit),
                        )
                        .child(controls),
                )
        };
        column()
            .gap(px(12.))
            .child(hero.mb(px(2.)))
            .child(metric(
                "go-dpi",
                1,
                "灵敏度",
                v.dpi.map_or("—".into(), |d| d.to_string()),
                Some(detail("DPI".into())),
                None,
                self.stage_choices(true, cx).into_any_element(),
            ))
            .child(metric(
                "go-polling",
                1,
                "轮询率",
                v.polling.map_or("—".into(), |p| p.to_string()),
                Some(detail("Hz".into())),
                None,
                polling.gap(px(6.)).flex_wrap().into_any_element(),
            ))
            .child(metric(
                "go-profiles",
                6,
                "当前配置",
                self.profile_label().to_owned(),
                None,
                self.state.board.active.map(|s| detail(format!("板载槽 {s}"))),
                profile
                    .min_w_0()
                    .max_w_full()
                    .gap(px(6.))
                    .flex_wrap()
                    .into_any_element(),
            ))
    }
}
