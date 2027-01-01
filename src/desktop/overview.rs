use device_core::profiles::Edit;

use super::*;

#[derive(IntoElement)]
pub(super) struct ProductCard {
    pub(super) compact:      bool,
    pub(super) wordmark:     AnyElement,
    pub(super) name:         SharedString,
    pub(super) info:         SharedString,
    pub(super) status:       AnyElement,
    pub(super) image:        Img,
    pub(super) image_share:  f32,
    pub(super) image_max:    Size<Pixels>,
    pub(super) illustration: bool,
}

impl ProductCard {
    pub(super) fn info(connection: &'static str, firmware: Option<&str>) -> SharedString {
        match firmware {
            Some(version) => format!("{connection} · 固件 v{version}").into(),
            None => connection.into(),
        }
    }

    pub(super) fn connection(connection: &Connection, cx: &App) -> AnyElement {
        let c = ThemeManager::current(cx).colors;
        let (state, tone, color) = match connection {
            Connection::Online => ("已连接", StatusTone::Success, c.success),
            Connection::Missing => ("已断开", StatusTone::Info, c.text_muted),
            Connection::Unresponsive => ("暂不可用", StatusTone::Warning, c.warning),
        };
        row()
            .gap(px(8.))
            .child(StatusDot::new("product-status-dot", state).tone(tone))
            .child(hint(state, cx).text_color(color).debug_selector(|| state.to_owned()))
            .into_any_element()
    }
}

impl RenderOnce for ProductCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = ThemeManager::current(cx);
        let compact = self.compact;
        let viewport = window.viewport_size();
        let padding_x = px(if compact { 24. } else { 34. });
        let padding_y = px(if compact { 53. } else { 49.5 });
        let model_size = if compact {
            24.
        } else if viewport.width < px(1040.) {
            27.
        } else {
            32.
        };
        let caption = if self.illustration {
            format!("{} 型号示意图", self.name).into()
        } else {
            self.name.clone()
        };
        let description = column()
            .id("product-description")
            .w_full()
            .max_h(viewport.height / 2.)
            .overflow_y_scroll()
            .child(
                div()
                    .debug_selector(|| self.name.to_string())
                    .flex_shrink_0()
                    .w_full()
                    .whitespace_normal()
                    .font_family(theme::DISPLAY)
                    .text_size(px(model_size))
                    .line_height(relative(1.2))
                    .font_weight(FontWeight::BOLD)
                    .child(self.name),
            )
            .child(
                hint(self.info.clone(), cx)
                    .debug_selector(|| self.info.to_string())
                    .flex_shrink_0()
                    .w_full()
                    .whitespace_normal()
                    .mt(px(8.))
                    .font_family(theme.typography.mono_family.clone())
                    .text_size(px(14.))
                    .line_height(px(21.)),
            );
        let wordmark_height = px(14.);
        let details = column()
            .flex_1()
            .min_w_0()
            .py(padding_y)
            .items_start()
            .child(
                row()
                    .debug_selector(|| "product-wordmark".to_owned())
                    .w_full()
                    .h(wordmark_height)
                    .line_height(wordmark_height)
                    .items_stretch()
                    .flex_shrink_0()
                    .mb(px(12.))
                    .child(self.wordmark),
            )
            .child(description)
            .child(
                div()
                    .debug_selector(|| "product-status".to_owned())
                    .flex_shrink_0()
                    .mt(px(24.))
                    .w_full()
                    .child(self.status),
            );
        let photo = column()
            .flex_shrink_0()
            .w(relative(self.image_share))
            .max_w(self.image_max.width)
            .max_h(self.image_max.height)
            .child(
                div()
                    .relative()
                    .w_full()
                    .min_h_0()
                    .aspect_ratio(self.image_max.width / self.image_max.height)
                    .child(
                        self.image
                            .id("product-image")
                            .debug_selector(|| "product-photo".to_owned())
                            .role(Role::Image)
                            .aria_label(caption)
                            .absolute()
                            .inset_0()
                            .size_full(),
                    ),
            )
            .when(self.illustration, |el| {
                el.child(
                    hint("型号示意图", cx)
                        .debug_selector(|| "gamepad-model-image".to_owned())
                        .flex_shrink_0()
                        .w_full()
                        .text_center()
                        .text_size(px(11.)),
                )
            });
        Card::new()
            .flex_row()
            .items_center()
            .gap(px(24.))
            .bg(rgb(0x111111))
            .px(padding_x)
            .py_0()
            .child(details)
            .child(photo)
    }
}

impl Periph {
    pub(super) fn overview(&self, compact: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let mono = theme.typography.mono_family.clone();
        let v = &self.state.values;
        let hero = ProductCard {
            compact,
            wordmark: div()
                .aspect_ratio(329. / 52.)
                .child(
                    img(self.razer_logo.clone())
                        .object_fit(ObjectFit::Contain)
                        .id("razer-wordmark")
                        .debug_selector(|| "razer-wordmark".to_owned())
                        .role(Role::Image)
                        .aria_label("RAZER")
                        .size_full(),
                )
                .into_any_element(),
            name: self.device_name().into(),
            info: ProductCard::info(
                if self.state.idle {
                    "HyperSpeed · 等待唤醒"
                } else {
                    "HyperSpeed · 2.4 GHz"
                },
                v.firmware.as_deref(),
            ),
            status: gpui::base::Button::new("go-power")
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
                .cursor_pointer()
                .rounded(px(8.))
                .focus_visible(|el| el.shadow(theme.metrics.focus_ring(c.focus)))
                .on_click(cx.listener(|ui, _, window, cx| ui.navigate(7, window, cx)))
                .child(self.battery_meter(cx))
                .into_any_element(),
            image: img(self.mouse.clone()).object_fit(ObjectFit::Cover),
            image_share: 0.31,
            image_max: size(px(216.), px(248.)),
            illustration: false,
        };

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
