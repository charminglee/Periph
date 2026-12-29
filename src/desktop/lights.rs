use Effect::*;
use device_core::Dimming;

use super::*;

const ALL: u16 = 0x0FFF;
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
                ui.effect_edited = true;
                cx.notify();
            }
        })
        .detach();
        speed
    }

    pub(super) fn light_switch(&self, cx: &mut Context<Self>) -> gpui::base::Switch {
        let on = self.state.values.brightness.is_some_and(|b| b > 0);
        let target = if on { 0 } else { self.state.preferences.last_brightness };
        switch(
            "灯光总开关",
            "灯光总开关",
            on,
            self.pending || self.state.values.brightness.is_none(),
            cx.listener(move |ui, _, _, cx| ui.submit(Command::Apply(Setting::Brightness(target)), cx)),
        )
    }

    pub(super) fn load_zone(&mut self, z: Zone, win: &mut Window, cx: &mut App) {
        self.lamp = z;
        self.effect_edited = false;
        self.level_edited = false;
        self.set_number(Field::ZonePower, z.brightness as u16, win, cx);
        self.light_speed
            .update(cx, |speed, cx| speed.set_value(z.speed as f32, win, cx));
        self.first_color
            .update(cx, |i, cx| i.set_value(format!("#{:06X}", z.color), win, cx));
        self.second_color.update(cx, |i, cx| {
            i.set_value(format!("#{:06X}", z.second.unwrap_or(0x3870EB)), win, cx)
        });
    }

    fn select(&mut self, mask: u16, win: &mut Window, cx: &mut Context<Self>) {
        self.selected = if self.multiple && mask != ALL && self.selected != ALL && self.selected != mask {
            self.selected ^ mask
        } else {
            mask
        };
        if let Some(l) = &self.state.lighting {
            let zone = l.zones[self.selected.trailing_zeros() as usize];
            self.load_zone(zone, win, cx);
        }
        cx.notify()
    }

    fn draft(&self, cx: &App) -> Result<Lighting, String> {
        if self.state.lighting.is_none() && self.selected != ALL {
            return Err("无法读取当前灯色，请先应用一次全区预设".into());
        }
        let mut lights = self.state.lighting.clone().unwrap_or_default();
        let mut zone = self.lamp;
        zone.brightness = self.read(Field::ZonePower, cx)? as u8;
        if matches!(zone.effect, Static | Tide | Reactive | Breathing | Starlight) && !zone.random {
            zone.color = color(&self.first_color, cx)?;
            if zone.second.is_some() || zone.effect == Tide {
                zone.second = Some(color(&self.second_color, cx)?);
            }
        }
        for (i, z) in lights.zones.iter_mut().enumerate() {
            if self.selected & (1 << i) == 0 {
                continue;
            }
            if self.effect_edited || self.state.lighting.is_none() {
                let brightness = z.brightness;
                *z = zone;
                z.brightness = brightness;
            }
            if self.level_edited {
                z.brightness = zone.brightness
            }
        }
        Ok(lights)
    }

    fn zone_map(&self, frame: Option<[[u8; 3]; 12]>, cx: &mut Context<Self>) -> Div {
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let m = &theme.metrics;
        let ty = &theme.typography;
        let mut area = div()
            .relative()
            .size(px(300.))
            .flex_shrink_0()
            .rounded(m.radius.md)
            .bg(rgb(0x111111))
            .overflow_hidden()
            .child(img(self.mouse.clone()).size_full().object_fit(ObjectFit::Cover));
        let coords = [
            (150., 93.),
            (93., 108.),
            (76.5, 141.),
            (73.5, 177.),
            (87., 216.),
            (115.5, 250.5),
            (150., 265.5),
            (184.5, 250.5),
            (207., 216.),
            (211.5, 177.),
            (210., 138.),
            (204., 99.),
        ];
        for (i, (x, y)) in coords.into_iter().enumerate() {
            let selected = self.selected & (1 << i) != 0;
            let name = if i == 0 {
                "滚轮".to_owned()
            } else {
                format!("底灯 {i}")
            };
            let [r, g, b] = frame.map_or([0; 3], |f| f[i]);
            let bg = Hsla::from(rgb(u32::from_be_bytes([0, r, g, b])));
            let light = u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114 > 145_000;
            let ring = if selected { px(3.) } else { px(0.) };
            let radius = px(12.) + ring;
            let mut shadows = vec![gpui::base::box_shadow(0., 0., 24., 9., bg.opacity(0.60))];
            if selected {
                shadows.push(gpui::base::box_shadow(0., 0., 14., 0., white().opacity(0.45)));
            }
            area = area.child(
                gpui::base::Button::new(("zone", i))
                    .debug_selector(|| format!("zone-{i}"))
                    .accessibility_label(name)
                    .aria_toggled(selected.into())
                    .absolute()
                    .left(px(x) - radius)
                    .top(px(y) - radius)
                    .size(radius * 2.)
                    .rounded_full()
                    .bg(bg)
                    .border(m.border * 2. + ring)
                    .border_color(if selected { c.accent } else { white().opacity(0.86) })
                    .shadow(shadows)
                    .font_family(ty.mono_family.clone())
                    .font_weight(ty.bold)
                    .text_size(ty.hint.size)
                    .text_color(if light { c.on_accent } else { c.accent })
                    .cursor_pointer()
                    .hover(|s| s.border_color(c.accent))
                    .focus_visible(|s| s.shadow(m.focus_ring(c.focus)))
                    .child(if i == 0 { "滚".to_owned() } else { i.to_string() })
                    .on_click(cx.listener(move |ui, _, win, cx| ui.select(1 << i, win, cx))),
            );
        }
        area
    }

    fn zones(&self, draft: Result<Lighting, String>, mixed: bool, cx: &mut Context<Self>) -> Section {
        let theme = ThemeManager::current(cx);
        let m = &theme.metrics;
        let frame = draft.as_ref().ok().map(|lights| lights.frame(0.6, 0., 0.8));
        let count = self.selected.count_ones();
        let index = self.selected.trailing_zeros() as usize;
        let note = match &draft {
            Err(message) => message.clone(),
            Ok(lights) if !lights.native() => "由后台驱动，退出后恢复设备灯效".to_owned(),
            Ok(_) => "由设备运行".to_owned(),
        };
        let settings = column()
            .flex_1()
            .min_w_0()
            .gap(m.spacing.lg)
            .child(
                row()
                    .gap(m.spacing.md)
                    .flex_wrap()
                    .child(
                        action_button("all", "全选")
                            .size(ButtonSize::Small)
                            .toggled(count == 12)
                            .on_click(cx.listener(|ui, _, win, cx| ui.select(ALL, win, cx))),
                    )
                    .child(
                        Toggle::checkbox("multi", "多选")
                            .inline_label(true)
                            .checked(self.multiple)
                            .on_change(cx.listener(|ui, &multiple, _, cx| {
                                ui.multiple = multiple;
                                cx.notify();
                            })),
                    ),
            )
            .child(self.number(Field::ZonePower, "分区亮度", "%", cx))
            .when(mixed, |el| {
                el.child(hint("选区设置不同，仅调整亮度会保留各区灯效。", cx))
            })
            .when(count == 1, |el| {
                el.child(
                    action_button(
                        "preview",
                        if self.state.preview_zone == Some(index) {
                            "预览中…"
                        } else {
                            "单区预览 3 秒"
                        },
                    )
                    .size(ButtonSize::Small)
                    .disabled(
                        self.pending
                            || frame.is_none()
                            || self.state.lights_hidden
                            || !self.state.values.brightness.is_some_and(|v| v > 0),
                    )
                    .on_click(cx.listener(move |ui, _, _, cx| {
                        if let Some(frame) = frame {
                            ui.submit(
                                Command::Preview {
                                    index,
                                    color: frame[index],
                                },
                                cx,
                            );
                        }
                    })),
                )
            })
            .when(count != 1, |el| el.child(hint("选择一个灯区可预览", cx)))
            .child(hint(note, cx).when(draft.is_err(), |el| el.text_color(theme.colors.danger)));
        section(format!("灯光分区 · 已选 {count} / 12 区"))
            .action(
                primary_button("apply-lights", "应用到选区")
                    .disabled(
                        self.pending
                            || draft.is_err()
                            || self.state.lights_hidden
                            || self.state.values.brightness == Some(0),
                    )
                    .on_click(cx.listener(|ui, _, _, cx| match ui.draft(cx) {
                        Ok(lights) => ui.submit(Command::Lights(Box::new(lights)), cx),
                        Err(e) => {
                            ui.message = Err(e);
                            cx.notify();
                        },
                    })),
            )
            .child(row().gap(m.spacing.xl).child(self.zone_map(frame, cx)).child(settings))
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
                        ui.effect_edited = true;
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
                            ui.effect_edited = true;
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
                                        ui.effect_edited = true;
                                        ui.lamp.reverse = reverse;
                                        cx.notify();
                                    }),
                                ))
                            }),
                    ),
            );
        }
        settings
    }

    pub(super) fn lights(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let draft = self.draft(cx);
        let mixed = draft.as_ref().is_ok_and(|lights| {
            let first = lights.zones[self.selected.trailing_zeros() as usize];
            lights
                .zones
                .iter()
                .enumerate()
                .any(|(i, z)| self.selected & (1 << i) != 0 && *z != first)
        });
        let selected = (!mixed || self.effect_edited).then_some(self.lamp.effect);
        let mut effects = Vec::with_capacity(EFFECTS.len());
        for (i, (effect, name)) in EFFECTS.into_iter().enumerate() {
            let active = selected == Some(effect);
            effects.push(
                chip(("lamp-effect-segment", i), name, active, false, cx)
                    .h(px(34.))
                    .px(px(14.))
                    .tab_stop(selected.unwrap_or(Static) == effect)
                    .on_click(cx.listener(move |ui, _, win, cx| {
                        if active {
                            return;
                        }
                        ui.effect_edited = true;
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
            .child(self.light_settings(cx))
            .child(self.zones(draft, mixed, cx));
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
