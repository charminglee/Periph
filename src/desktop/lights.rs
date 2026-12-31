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

pub(super) fn color(input: &Entity<InputState>, cx: &App) -> Option<u32> {
    let value = input.read(cx).value();
    let text = value.trim();
    let text = text.strip_prefix('#').unwrap_or(text);
    if text.len() != 6 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(text, 16).ok()
}

impl Periph {
    pub(super) fn light_speed(cx: &mut Context<Self>) -> Entity<SliderState> {
        let speed = cx.new(|_| SliderState::new().min(1.).max(5.).step(1.).default_value(3.));
        cx.subscribe(&speed, |ui, _, event, cx| {
            if let SliderEvent::Change(value) = event {
                ui.lamp.speed = value.end() as u8;
                ui.apply_lighting(cx);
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

    pub(super) fn apply_lighting(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        self.lamp_dirty = true;
        if self.pending || self.state.lights_hidden || self.state.values.brightness == Some(0) {
            return;
        }
        let Some(lights) = self.draft(cx) else { return };
        self.lamp_dirty = false;
        if self.state.lighting.as_ref() != Some(&lights) {
            self.submit(Command::Lights(Box::new(lights)), cx);
        }
    }

    fn draft(&self, cx: &App) -> Option<Lighting> {
        let mut zone = self.lamp;
        zone.brightness = 100;
        if matches!(zone.effect, Static | Tide | Reactive | Breathing | Starlight) && !zone.random {
            zone.color = color(&self.first_color, cx)?;
            if zone.second.is_some() || zone.effect == Tide {
                zone.second = Some(color(&self.second_color, cx)?);
            }
        }
        Some(Lighting { zones: [zone; 12] })
    }

    fn palette(
        &self,
        label: &'static str,
        id: &'static str,
        input: &Entity<InputState>,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = ThemeManager::current(cx);
        let value = color(input, cx);
        let field = input.clone();
        let picker = ColorPicker::new(id, value)
            .label(label)
            .colors([
                0x35D6A0, 0x44D62C, 0x38BDF8, 0x145AF2, 0xE84C1E, 0xFFCA16, 0xF43F5E, 0xFFFFFF,
            ])
            .swatch_size(px(24.))
            .on_change(cx.listener(move |ui, &hex, window, cx| {
                field.update(cx, |v, cx| v.set_value(format!("#{hex:06X}"), window, cx));
                ui.apply_lighting(cx);
            }));
        row()
            .gap(theme.metrics.spacing.md)
            .child(div().flex_1().text_color(theme.colors.text_muted).child(label))
            .child(picker)
            .child(
                div()
                    .size(px(28.))
                    .rounded(px(6.))
                    .border(theme.metrics.border)
                    .border_color(theme.colors.border)
                    .bg(rgb(value.unwrap_or_default())),
            )
            .child(
                div()
                    .w(px(84.))
                    .child(TextInput::new(input).surface(Surface::Inverse).invalid(value.is_none())),
            )
    }

    fn light_settings(&self, cx: &mut Context<Self>) -> Section {
        let theme = ThemeManager::current(cx);
        let effect = self.lamp.effect;
        let mut settings = section("亮度与色彩");
        if self.state.values.brightness.is_some() {
            settings = settings.child(self.number(Field::Brightness, "亮度", "%", cx).mb(px(3.)));
        }
        if matches!(effect, Breathing | Starlight | Tide) {
            let dual = effect == Tide || self.lamp.second.is_some();
            let selected = if self.lamp.random { 2 } else { usize::from(dual) };
            let choices = ["单色", "双色", "随机"]
                .into_iter()
                .enumerate()
                .skip(usize::from(effect == Tide))
                .map(|(i, name)| (name, i));
            let mode = Segmented::new("color-mode", selected)
                .label("色彩模式")
                .options(choices)
                .on_change(cx.listener(move |ui, &mode, _, cx| {
                    ui.lamp.random = mode == 2;
                    if effect != Tide {
                        ui.lamp.second = (mode == 1).then_some(0x3870EB);
                    }
                    ui.apply_lighting(cx);
                }));
            settings = settings.child(
                row()
                    .justify_between()
                    .child(div().text_color(theme.colors.text_muted).child("色彩"))
                    .child(mode),
            );
            if !self.lamp.random {
                settings = settings.child(self.palette("主色", "swatch", &self.first_color, cx));
                if dual {
                    settings = settings.child(self.palette("副色", "second-swatch", &self.second_color, cx));
                }
            }
        } else if matches!(effect, Static | Reactive) {
            settings = settings.child(self.palette("色彩", "swatch", &self.first_color, cx));
        }
        if effect != Static {
            let caption = match effect {
                Reactive | Starlight => "持续时间",
                Audio => "强度",
                _ => "速度",
            };
            settings = settings.child(slider_row(
                caption,
                div()
                    .font_family(theme.typography.mono_family.clone())
                    .child(format!("档 {}", self.lamp.speed)),
                Slider::new(&self.light_speed, caption),
                cx,
            ));
        }
        if matches!(effect, Wave | Tide) {
            settings = settings.child(switch_line(
                "反转方向",
                switch(
                    "reverse",
                    "反转方向",
                    self.lamp.reverse,
                    false,
                    cx.listener(|ui, &reverse, _, cx| {
                        ui.lamp.reverse = reverse;
                        ui.apply_lighting(cx);
                    }),
                ),
                cx,
            ));
        }
        settings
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
                chip(("lamp-effect-segment", i), name, active, off && self.pending, cx)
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
                        if ui.lamp.effect != effect {
                            ui.lamp.effect = effect;
                            ui.lamp.random = false;
                            ui.lamp.second = (effect == Tide).then_some(0x3870EB);
                            ui.lamp.speed = 3;
                            ui.lamp.reverse = false;
                            ui.light_speed.update(cx, |speed, cx| speed.set_value(3., win, cx));
                        }
                        ui.apply_lighting(cx);
                    })),
            );
        }
        let mut body = column()
            .gap(CARD_GAP)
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
            body = body.child(section("无线智能调光").action(choices).child(hint(
                "无线使用时，灯光自动降至所选亮度。0% 表示暂时熄灯，「关闭」表示不调光。",
                cx,
            )));
        }
        body
    }
}
