use device_core::profiles::Edit;

use super::*;

pub(super) fn product_card(compact: bool) -> Card {
    Card::new()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(24.))
        .bg(rgb(0x111111))
        .px(px(if compact { 24. } else { 34. }))
        .py(px(26.))
}

pub(super) fn device_info(compact: bool, wordmark: impl IntoElement+Styled) -> Div {
    column()
        .flex_1()
        .min_w_0()
        .self_start()
        .items_start()
        .pt(px(if compact { 27. } else { 23.5 }))
        .child(wordmark.h(px(14.)).mb(px(2.)))
}

pub(super) fn connection_label(text: impl Into<SharedString>, cx: &App) -> Div {
    hint(text, cx)
        .font_family(ThemeManager::current(cx).typography.mono_family.clone())
        .text_size(px(14.))
        .line_height(px(21.))
}

impl Periph {
    pub(super) fn overview(&self, compact: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let mono = theme.typography.mono_family.clone();
        let v = &self.state.values;
        let model_size = if compact {
            24.
        } else if window.viewport_size().width < px(1040.) {
            27.
        } else {
            32.
        };
        let hero = product_card(compact)
            .min_h(px(256.))
            .child(
                device_info(
                    compact,
                    img(self.razer_logo.clone())
                        .object_fit(ObjectFit::Contain)
                        .id("razer-wordmark")
                        .debug_selector(|| "razer-wordmark".to_owned())
                        .role(Role::Image)
                        .aria_label("RAZER")
                        .w(px(89.)),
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
                .child(connection_label(
                    if self.state.idle {
                        "HyperSpeed · 等待唤醒"
                    } else {
                        "HyperSpeed · 2.4 GHz"
                    },
                    cx,
                ))
                .child(
                    gpui::base::Button::new("go-power")
                        .accessibility_label(format!(
                            "电量 {}，{}，查看电源设置",
                            self.battery(),
                            self.charging_status()
                        ))
                        .debug_selector(|| "go-power".to_string())
                        .flex()
                        .flex_col()
                        .items_start()
                        .w_full()
                        .max_w(px(280.))
                        .mt(px(28.))
                        .cursor_pointer()
                        .rounded(px(8.))
                        .focus_visible(|el| el.shadow(theme.metrics.focus_ring(c.focus)))
                        .on_click(cx.listener(|ui, _, window, cx| ui.navigate(7, window, cx)))
                        .child(self.battery_meter(cx)),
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
                    pill(id, rate.to_string(), active, self.pending, cx)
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
        column()
            .gap(CARD_GAP)
            .child(hero)
            .child(metric(
                ("go-dpi", 1, "灵敏度"),
                v.dpi.map_or("—".into(), |d| d.to_string()),
                Some(detail("DPI".into())),
                None,
                self.stage_choices(true, cx).into_any_element(),
                cx,
            ))
            .child(metric(
                ("go-polling", 1, "轮询率"),
                v.polling.map_or("—".into(), |p| p.to_string()),
                Some(detail("Hz".into())),
                None,
                polling.gap(px(6.)).flex_wrap().into_any_element(),
                cx,
            ))
            .child(metric(
                ("go-profiles", 6, "当前配置"),
                self.profile_label().to_owned(),
                None,
                self.state.board.active.map(|s| detail(format!("板载槽 {s}"))),
                profile
                    .min_w_0()
                    .max_w_full()
                    .gap(px(6.))
                    .flex_wrap()
                    .into_any_element(),
                cx,
            ))
    }
}

pub(super) fn metric(
    (id, page, label): (&'static str, usize, &'static str),
    value: String,
    unit: Option<Div>,
    extra: Option<Div>,
    controls: AnyElement,
    cx: &Context<Periph>,
) -> Stateful<Div> {
    let theme = ThemeManager::current(cx);
    let c = theme.colors;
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
        .px(CARD_X)
        .py(CARD_Y)
        .gap(CARD_GAP)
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
}
