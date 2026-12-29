use device_core::profiles::Edit;

use super::*;

impl Center {
    pub(super) fn overview(&self, compact: bool, cx: &mut Context<Self>) -> Div {
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let mono = theme.typography.mono_family.clone();
        let v = &self.state.values;
        let charging = match v.charging {
            Some(true) => "充电中",
            Some(false) => "未充电",
            None => "充电状态未知",
        };
        let hero = Card::new()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(24.))
            .bg(c.inverse_surface)
            .px(px(if compact { 24. } else { 34. }))
            .py(px(26.))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .items_start()
                    .gap(px(8.))
                    .child(
                        hint("RAZER", cx)
                            .font_family(mono.clone())
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c.success),
                    )
                    .child(
                        div()
                            .text_size(px(if compact { 24. } else { 29. }))
                            .line_height(px(38.))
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
                        .text_size(px(14.)),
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
                            .mt(px(20.))
                            .gap(px(10.))
                            .cursor_pointer()
                            .rounded(px(8.))
                            .focus_visible(|el| el.bg(c.surface_hover))
                            .on_click(cx.listener(|ui, _, window, cx| ui.navigate(7, window, cx)))
                            .child(
                                row()
                                    .gap(px(9.))
                                    .child(self.battery_icon(px(24.), c.success))
                                    .child(
                                        div()
                                            .font_family(mono.clone())
                                            .text_size(px(18.))
                                            .font_weight(FontWeight::BOLD)
                                            .child(self.battery()),
                                    )
                                    .child(hint(charging, cx)),
                            )
                            .child(
                                ProgressBar::new("battery", "电量")
                                    .animated(false)
                                    .height(px(5.))
                                    .tone(ProgressTone::Success)
                                    .value(f32::from(v.battery.unwrap_or_default()) / 100.),
                            ),
                    ),
            )
            .child(
                img(self.mouse.clone())
                    .flex_shrink_0()
                    .size(px(if compact { 194. } else { 240. }))
                    .object_fit(ObjectFit::Cover),
            );

        let metric = |id: &'static str, page, label, value: String, unit: String, extra: String, controls: Div| {
            div()
                .id(id)
                .debug_selector(|| id.to_owned())
                .cursor_pointer()
                .rounded(theme.metrics.radius.lg)
                .bg(c.surface)
                .border_1()
                .border_color(c.rule)
                .hover(|el| el.border_color(c.border))
                .on_click(cx.listener(move |ui, _, window, cx| ui.navigate(page, window, cx)))
                .child(
                    column()
                        .px(px(22.))
                        .py(px(18.))
                        .gap(px(10.))
                        .child(
                            row()
                                .justify_between()
                                .child(hint(label, cx).text_size(px(13.)))
                                .child(hint(extra, cx)),
                        )
                        .child(
                            row()
                                .flex_wrap()
                                .justify_between()
                                .gap(px(12.))
                                .child(
                                    row()
                                        .min_w_0()
                                        .gap(px(10.))
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(26.))
                                                .line_height(px(31.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(value),
                                        )
                                        .child(
                                            hint(unit, cx)
                                                .font_family(mono.clone())
                                                .when(id == "go-dpi", |el| el.text_color(c.success)),
                                        ),
                                )
                                .child(controls),
                        ),
                )
        };
        let stages = v.stages.as_ref().map_or_else(String::new, |stages| {
            let paused = &self.state.preferences.disabled_stages;
            let slot = paused
                .iter()
                .fold(stages.active, |slot, p| slot + usize::from(p.slot <= slot));
            format!("档 {} / {}", slot + 1, stages.values.len() + paused.len())
        });
        let profile = Segmented::new("overview-profile", self.state.current_profile)
            .options(self.state.library.profiles.iter().map(|p| (p.name.clone(), Some(p.id))))
            .label("切换配置")
            .chips(true)
            .wrap(true)
            .disabled(self.pending)
            .on_change(cx.listener(|ui, id: &Option<u32>, _, cx| {
                if let Some(id) = id {
                    ui.edit(Edit::Activate(*id), cx);
                }
            }));
        column()
            .gap(px(14.))
            .child(hero)
            .child(metric(
                "go-dpi",
                1,
                "灵敏度",
                v.dpi.map_or("—".into(), |d| d.to_string()),
                stages,
                String::new(),
                self.stage_choices(true, cx),
            ))
            .child(metric(
                "go-polling",
                1,
                "轮询率",
                v.polling.map_or("—".into(), |p| p.to_string()),
                "Hz".into(),
                String::new(),
                row().when_some(v.polling, |el, hz| el.child(self.polling_choices(hz, cx).chips(true))),
            ))
            .child(metric(
                "go-profiles",
                6,
                "当前配置",
                self.profile_label().to_owned(),
                String::new(),
                self.state
                    .board
                    .active
                    .map_or_else(String::new, |s| format!("板载槽 {s}")),
                row().min_w_0().max_w_full().child(profile),
            ))
    }
}
