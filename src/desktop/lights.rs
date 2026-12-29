use Effect::*;
use device_core::Dimming;

use super::*;

const EFFECTS: [(Effect, &str); 9] = [
    (Static, "静态"),
    (Spectrum, "光谱循环"),
    (Breathing, "呼吸"),
    (Starlight, "星光"),
    (Wave, "波浪"),
    (Tide, "潮汐"),
    (Reactive, "响应"),
    (Fire, "火焰"),
    (Audio, "音频计"),
];

fn color(input: &Entity<InputState>, cx: &App) -> Result<u32, String> {
    let value = input.read(cx).value();
    let text = value.trim().trim_start_matches('#');
    if text.len() == 6
        && let Ok(c) = u32::from_str_radix(text, 16)
    {
        return Ok(c);
    }
    Err("颜色应为六位十六进制，例如 35D6A0".into())
}

impl Center {
    pub(super) fn light_speed(cx: &mut Context<Self>) -> Entity<SliderState> {
        let speed = cx.new(|_| SliderState::new().min(1.).max(5.).step(1.).default_value(3.));
        cx.subscribe(&speed, |ui, _, event, cx| {
            if let SliderEvent::Change(value) = event {
                ui.lamp.speed = value.end() as u8;
                cx.notify();
            }
        })
        .detach();
        speed
    }

    pub(super) fn load_lighting(&mut self, win: &mut Window, cx: &mut App) {
        let z = self
            .state
            .lighting
            .as_ref()
            .map(|lights| lights.zones[0])
            .unwrap_or_default();
        self.lamp = z;
        self.light_speed
            .update(cx, |speed, cx| speed.set_value(z.speed as f32, win, cx));
        self.first_color
            .update(cx, |i, cx| i.set_value(format!("#{:06X}", z.color), win, cx));
        self.second_color.update(cx, |i, cx| {
            i.set_value(format!("#{:06X}", z.second.unwrap_or(0x3870EB)), win, cx)
        });
    }

    fn draft(&self, cx: &App) -> Result<Lighting, String> {
        let mut zone = self.lamp;
        zone.brightness = 100;
        if matches!(zone.effect, Static | Tide | Reactive | Breathing | Starlight) && !zone.random {
            zone.color = color(&self.first_color, cx)?;
            if zone.second.is_some() || zone.effect == Tide {
                zone.second = Some(color(&self.second_color, cx)?);
            }
        }
        Ok(Lighting { zones: [zone; 12] })
    }

    fn palette(&self, cx: &mut Context<Self>) -> Div {
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let m = &theme.metrics;
        let first = color(&self.first_color, cx);
        let mut colors = row().gap(px(8.)).flex_wrap();
        for (i, hex) in [
            0x35D6A0u32,
            0x44D62C,
            0x38BDF8,
            0x145AF2,
            0xE84C1E,
            0xFFCA16,
            0xF43F5E,
            0xFFFFFF,
        ]
        .into_iter()
        .enumerate()
        {
            let selected = first == Ok(hex);
            colors = colors.child(
                gpui::base::Button::new(("swatch", i))
                    .debug_selector(|| format!("swatch-{i}"))
                    .accessibility_label(format!("主色 {hex:06X}"))
                    .aria_toggled(selected.into())
                    .size(px(24.))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(rgb(hex))
                    .border(if selected { m.border * 2. } else { m.border })
                    .border_color(if selected { white() } else { c.border })
                    .cursor_pointer()
                    .hover(|s| s.border_color(c.accent))
                    .focus_visible(|s| s.shadow(m.focus_ring(c.focus)))
                    .on_click(cx.listener(move |ui, _, w, cx| {
                        ui.first_color
                            .update(cx, |v, cx| v.set_value(format!("#{hex:06X}"), w, cx));
                        cx.notify();
                    })),
            );
        }
        for (i, input) in [&self.first_color, &self.second_color].into_iter().enumerate() {
            if i == 1 && self.lamp.second.is_none() {
                continue;
            }
            let value = color(input, cx);
            colors = colors.child(
                row()
                    .gap(px(8.))
                    .flex_shrink_0()
                    .when(i == 1, |el| {
                        el.ml(px(4.)).child(hint("副色", cx)).child(
                            div()
                                .size(px(28.))
                                .rounded(px(6.))
                                .border(m.border)
                                .border_color(c.border)
                                .bg(rgb(*value.as_ref().unwrap_or(&0))),
                        )
                    })
                    .child(
                        div()
                            .w(px(92.))
                            .child(TextInput::new(input).surface(Surface::Inverse).invalid(value.is_err())),
                    ),
            );
        }
        colors
    }

    fn light_settings(&self, cx: &mut Context<Self>) -> Section {
        let theme = ThemeManager::current(cx);
        let effect = self.lamp.effect;
        let mut settings = section("亮度与色彩");
        if self.state.values.brightness.is_some() {
            settings = settings.child(self.number(Field::Brightness, "亮度", "%", cx).mb(px(3.)));
        }
        if matches!(effect, Static | Reactive | Tide | Breathing | Starlight) {
            let mut colors = if self.lamp.random { row() } else { self.palette(cx) };
            if matches!(effect, Breathing | Starlight | Tide) {
                let selected = if self.lamp.random {
                    2
                } else {
                    usize::from(effect == Tide || self.lamp.second.is_some())
                };
                let choices = ["单色", "双色", "随机"]
                    .into_iter()
                    .enumerate()
                    .skip(usize::from(effect == Tide))
                    .map(|(i, name)| (name, i));
                colors = colors.child(
                    Segmented::new("color-mode", selected)
                        .label("色彩模式")
                        .options(choices)
                        .on_change(cx.listener(move |ui, &mode, _, cx| {
                            ui.lamp.random = mode == 2;
                            if effect != Tide {
                                ui.lamp.second = (mode == 1).then_some(0x3870EB);
                            }
                            cx.notify();
                        })),
                );
            }
            settings = settings.child(colors);
        }
        if effect != Static {
            let caption = match effect {
                Reactive | Starlight => "持续时间",
                Audio => "强度",
                _ => "速度",
            };
            settings = settings.child(
                row()
                    .gap(px(14.))
                    .child(
                        slider_row(
                            caption,
                            div()
                                .font_family(theme.typography.mono_family.clone())
                                .child(format!("档 {}", self.lamp.speed)),
                            Slider::new(&self.light_speed, caption),
                            cx,
                        )
                        .flex_1(),
                    )
                    .child(
                        row()
                            .flex_1()
                            .min_w_0()
                            .justify_between()
                            .text_color(theme.colors.text_muted)
                            .when(matches!(effect, Wave | Tide), |el| {
                                el.child("反转方向").child(switch(
                                    "reverse",
                                    "反转方向",
                                    self.lamp.reverse,
                                    false,
                                    cx.listener(|ui, &reverse, _, cx| {
                                        ui.lamp.reverse = reverse;
                                        cx.notify();
                                    }),
                                ))
                            }),
                    ),
            );
        }
        let draft = self.draft(cx);
        let status = match &draft {
            Err(error) => hint(error.clone(), cx).text_color(theme.colors.danger),
            Ok(lights) if lights.native() => hint("由设备运行", cx),
            Ok(_) => hint("由后台驱动，退出后恢复设备灯效", cx),
        };
        let apply = primary_button("apply-lights", "应用灯效")
            .disabled(self.pending || draft.is_err() || self.state.lights_hidden)
            .on_click(cx.listener(|ui, _, _, cx| match ui.draft(cx) {
                Ok(lights) => ui.submit(Command::Lights(Box::new(lights)), cx),
                Err(error) => {
                    ui.message = Err(error);
                    cx.notify();
                },
            }));
        settings.child(row().justify_between().child(status).child(apply))
    }

    pub(super) fn lights(&self, compact: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let padding = px(if compact { 11. } else { 14. });
        let brightness = self.state.values.brightness;
        let off = brightness == Some(0);
        let mut effects = Vec::with_capacity(EFFECTS.len() + 1);
        effects.push(
            chip("lamp-off", "关闭", off, self.pending || brightness.is_none(), cx)
                .h(px(34.))
                .px(padding)
                .tab_stop(off)
                .on_click(cx.listener(move |ui, _, _, cx| {
                    if !off {
                        ui.submit(Command::Apply(Setting::Brightness(0)), cx);
                    }
                })),
        );
        for (i, (effect, name)) in EFFECTS.into_iter().enumerate() {
            let active = !off && self.lamp.effect == effect;
            effects.push(
                chip(("lamp-effect-segment", i), name, active, self.pending, cx)
                    .h(px(34.))
                    .px(padding)
                    .tab_stop(active)
                    .on_click(cx.listener(move |ui, _, win, cx| {
                        if off {
                            ui.submit(
                                Command::Apply(Setting::Brightness(ui.state.preferences.last_brightness)),
                                cx,
                            );
                        }
                        if ui.lamp.effect == effect {
                            return;
                        }
                        ui.lamp.effect = effect;
                        ui.lamp.random = false;
                        ui.lamp.second = (effect == Tide).then_some(0x3870EB);
                        ui.lamp.speed = 3;
                        ui.lamp.reverse = false;
                        ui.light_speed.update(cx, |speed, cx| speed.set_value(3., win, cx));
                        cx.notify();
                    })),
            );
        }
        let mut body = column()
            .gap(px(14.))
            .when(self.state.lights_hidden, |el| {
                el.child(InlineNotice::new("lights-hidden", "自动熄灯中，唤醒后恢复当前设置。"))
            })
            .child(
                section("灯效").child(
                    choice_group("lamp-effect", "灯效", effects, window, cx)
                        .flex_wrap()
                        .gap(px(8.)),
                ),
            )
            .when(!off, |el| el.child(self.light_settings(cx)));
        if let Some(dim) = &self.state.values.dimming {
            let choices = Segmented::new("dim", dim.clone())
                .label("无线智能调光")
                .options([
                    ("关闭", Dimming::Off),
                    ("0%", Dimming::Dark),
                    ("25%", Dimming::Quarter),
                    ("50%", Dimming::Half),
                ])
                .disabled(self.pending)
                .on_change(cx.listener(|ui, value: &Dimming, _, cx| {
                    ui.submit(Command::Apply(Setting::Dimming(value.clone())), cx)
                }));
            body = body.child(card().child(SettingRow::new("无线智能调光", choices)));
        }
        body
    }
}
