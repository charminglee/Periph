use device_core::keyboard::Light;
use vendor_atk::lighting::{AMBIENT, backlight_mode, backlight_speed_percent, zone_mode};

use super::*;

pub(super) fn slider(brightness: bool, cx: &mut Context<Periph>) -> Entity<SliderState> {
    let slider = cx.new(|_| SliderState::new().min(0.).max(100.).step(1.));
    cx.subscribe(&slider, move |ui, _, event, cx| {
        if let SliderEvent::Release(value) = event {
            let value = value.end() as u8;
            let backlight = ui.keyboard.zone == LightZone::Backlight;
            ui.change_light(
                |light| {
                    if brightness {
                        light.brightness_percent = value;
                    } else {
                        light.speed_raw = value;
                        light.speed_percent = if backlight {
                            backlight_speed_percent(value)
                        } else {
                            value
                        };
                    }
                },
                cx,
            );
        }
        cx.notify();
    })
    .detach();
    slider
}

impl Keyboard {
    fn current_light(&self) -> Option<&Light> {
        let lights = &self.snapshot.data.as_ref()?.lighting;
        match self.zone {
            LightZone::Backlight => Some(&lights.backlight),
            LightZone::Logo => Some(&lights.logo),
            LightZone::AllAmbient => lights.ambient.get("BR"),
            LightZone::Ambient(id) => lights.ambient.get(*AMBIENT.get(usize::from(id))?),
        }
    }

    fn supports_colorful(&self, mode: u8) -> bool {
        self.zone == LightZone::Backlight && matches!(mode, 31 | 36 | 39 | 41)
    }

    fn can_edit_rgb(&self, light: &Light) -> bool {
        if self.zone == LightZone::Backlight {
            matches!(light.mode, 2..=9 | 11 | 26 | 28) || (self.supports_colorful(light.mode) && !light.colorful)
        } else {
            matches!(light.mode, 2 | 3)
        }
    }

    pub(super) fn load_light(&self, window: &mut Window, cx: &mut App) {
        let Some(light) = self.current_light() else { return };
        self.brightness
            .update(cx, |s, cx| s.set_value(f32::from(light.brightness_percent), window, cx));
        self.speed.update(cx, |s, cx| {
            s.set_max(if self.zone == LightZone::Backlight { 255. } else { 100. }, window, cx);
            s.set_value(f32::from(light.speed_raw), window, cx);
        });
        let [r, g, b] = light.rgb;
        self.color.update(cx, |input, cx| {
            input.set_value(format!("#{r:02X}{g:02X}{b:02X}"), window, cx)
        });
    }
}

impl Periph {
    fn change_light(&mut self, update: impl FnOnce(&mut Light), cx: &mut Context<Self>) {
        let keyboard = &self.keyboard;
        let Some(current) = keyboard.current_light() else {
            return;
        };
        let mut light = current.clone();
        update(&mut light);
        if light != *current || keyboard.zone == LightZone::AllAmbient {
            self.submit_keyboard(
                KeyboardCommand::SetLight {
                    zone: keyboard.zone,
                    light,
                },
                cx,
            );
        }
    }

    pub(super) fn apply_keyboard_color(&mut self, cx: &mut Context<Self>) {
        let keyboard = &self.keyboard;
        if !keyboard.active || keyboard.page != 4 {
            return;
        }
        let Some(light) = keyboard.current_light() else { return };
        let Some(hex) = lights::color(&keyboard.color, cx) else {
            return;
        };
        let [_, r, g, b] = hex.to_be_bytes();
        if !keyboard.can_edit_rgb(light) || light.rgb == [r, g, b] {
            return;
        }
        let backlight = keyboard.zone == LightZone::Backlight;
        self.change_light(
            |light| {
                light.rgb = [r, g, b];
                if backlight {
                    light.colorful = false;
                }
            },
            cx,
        );
    }

    fn keyboard_palette(&self, cx: &Context<Self>) -> Div {
        let theme = ThemeManager::current(cx);
        let keyboard = &self.keyboard;
        let value = lights::color(&keyboard.color, cx);
        let disabled = keyboard.pending.is_some();
        let picker = ColorPicker::new("atk-palette", value)
            .label("色彩")
            .colors([
                0x13A8A8, 0x52C41A, 0x8BBB11, 0xFADB14, 0xFA8C16, 0xF5222D, 0xFF8FBE, 0x1677FF, 0x722ED1, 0xEB2F96,
                0xFFFFFF, 0x000000,
            ])
            .swatch_size(px(24.))
            .disabled(disabled)
            .on_change(cx.listener(|ui, &hex, window, cx| {
                if ui.keyboard.pending.is_none() {
                    ui.keyboard
                        .color
                        .update(cx, |input, cx| input.set_value(format!("#{hex:06X}"), window, cx));
                    ui.apply_keyboard_color(cx);
                    cx.notify();
                }
            }));
        row()
            .gap(px(10.))
            .flex_wrap()
            .child(div().flex_1().text_color(theme.colors.text_muted).child("色彩"))
            .child(picker)
            .child(
                div()
                    .size(px(28.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(theme.colors.border)
                    .bg(rgb(value.unwrap_or_default())),
            )
            .child(
                div().w(px(86.)).child(
                    TextInput::new(&keyboard.color)
                        .surface(Surface::Inverse)
                        .invalid(value.is_none())
                        .disabled(disabled),
                ),
            )
    }

    pub(super) fn keyboard_lighting(&self, state: &KeyboardState, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let keyboard = &self.keyboard;
        let disabled = keyboard.pending.is_some() || keyboard.snapshot.lights_hidden;
        let tab = match keyboard.zone {
            LightZone::Ambient(_) => LightZone::AllAmbient,
            zone => zone,
        };
        let tabs = Segmented::new("atk-light-tabs", tab)
            .label("灯区")
            .full_width(true)
            .options([
                ("背光灯", LightZone::Backlight),
                ("LOGO 灯", LightZone::Logo),
                ("环绕灯组", LightZone::AllAmbient),
            ])
            .disabled(disabled)
            .on_change(cx.listener(|ui, &zone, window, cx| {
                ui.keyboard.zone = zone;
                ui.keyboard.load_light(window, cx);
                cx.notify();
            }));
        let mut page = column().gap(px(14.)).child(tabs);
        let Some(light) = keyboard.current_light() else {
            return page.child(InlineNotice::new("atk-zone-missing", "未读取到当前灯区，请刷新重试。"));
        };
        let backlight = tab == LightZone::Backlight;
        let mode = light.mode;
        let off_mode = if backlight { 0 } else { 4 };
        let choices = std::iter::once(off_mode)
            .chain((0..=u8::MAX).filter(|&id| id != off_mode))
            .filter_map(|id| {
                let name = if backlight { backlight_mode(id) } else { zone_mode(id) }?;
                let selected = mode == id;
                Some(
                    chip(format!("atk-mode-{id}"), name, selected, disabled, cx)
                        .h(px(34.))
                        .px(px(13.))
                        .tab_stop(selected)
                        .on_click(cx.listener(move |ui, _, _, cx| {
                            ui.change_light(|light| light.mode = id, cx);
                        })),
                )
            })
            .collect::<Vec<_>>();
        let effects = choice_group("atk-modes", "灯效", choices, window, cx)
            .flex_wrap()
            .gap(px(8.));
        page = page.child(section("灯效").child(effects));
        if tab == LightZone::AllAmbient {
            let buttons = [
                ("全部", LightZone::AllAmbient),
                ("左上 TL", LightZone::Ambient(4)),
                ("左 L", LightZone::Ambient(3)),
                ("左下 BL", LightZone::Ambient(1)),
                ("右上 TR", LightZone::Ambient(5)),
                ("右 R", LightZone::Ambient(2)),
                ("右下 BR", LightZone::Ambient(0)),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (name, zone))| {
                let active = keyboard.zone == zone;
                chip(format!("atk-region-{i}"), name, active, disabled, cx)
                    .tab_stop(active)
                    .on_click(cx.listener(move |ui, _, window, cx| {
                        ui.keyboard.zone = zone;
                        ui.keyboard.load_light(window, cx);
                        cx.notify();
                    }))
            })
            .collect::<Vec<_>>();
            let mixed =
                keyboard.zone == LightZone::AllAmbient && state.lighting.ambient.values().any(|zone| zone != light);
            page = page.child(
                section("应用区域")
                    .child(
                        choice_group("atk-region", "应用区域", buttons, window, cx)
                            .flex_wrap()
                            .gap(px(8.)),
                    )
                    .when(mixed, |el| {
                        el.child(hint(
                            "各区设置不同。此处显示右下区，调整会将整套灯效同步到全部六区。",
                            cx,
                        ))
                    }),
            );
        }
        let has_speed = match (backlight, mode) {
            (true, 1..=5 | 30) | (false, 3) => false,
            (true, 6..=9 | 11 | 13 | 14 | 19 | 23 | 25 | 26 | 28 | 31 | 36 | 39 | 41) | (false, 0..=2) => true,
            _ => return page,
        };
        let custom = backlight && mode == 1;
        if custom {
            let dirty = !keyboard.paint.is_empty();
            let save = primary_button("atk-paint-save", "保存配色")
                .disabled(disabled || !dirty)
                .on_click(cx.listener(|ui, _, _, cx| {
                    ui.submit_keyboard(KeyboardCommand::SetCustomKeyColors(ui.keyboard.paint.clone()), cx)
                }));
            let cancel = action_button("atk-paint-cancel", "取消")
                .disabled(disabled || !dirty)
                .on_click(cx.listener(|ui, _, _, cx| {
                    ui.keyboard.paint.clear();
                    cx.notify();
                }));
            page = page.child(
                card()
                    .bg(rgb(0x111111))
                    .p(px(16.))
                    .child(
                        row()
                            .gap(px(8.))
                            .child(
                                hint(format!("点击键帽应用下方颜色 · 已涂 {} 键", keyboard.paint.len()), cx).flex_1(),
                            )
                            .child(cancel)
                            .child(save),
                    )
                    .child(self.key_grid(cx)),
            );
        }
        let slider = |name, state: &Entity<SliderState>| {
            let slider = state.read(cx);
            let percent = (slider.value().end() * 100. / slider.max_value()).ceil() as u8;
            slider_row(
                name,
                div().child(format!("{percent}%")),
                Slider::new(state, name).disabled(disabled),
                cx,
            )
        };
        let mut settings = section("灯效设置").child(slider("亮度", &keyboard.brightness));
        if keyboard.supports_colorful(mode) {
            settings = settings.child(switch_line(
                "全彩模式",
                switch(
                    "atk-colorful",
                    "全彩模式",
                    light.colorful,
                    disabled,
                    cx.listener(|ui, &on, _, cx| ui.change_light(|light| light.colorful = on, cx)),
                ),
                cx,
            ));
        }
        if custom || keyboard.can_edit_rgb(light) {
            settings = settings.child(self.keyboard_palette(cx));
        }
        if has_speed {
            settings = settings.child(slider("速度", &keyboard.speed));
        }
        page.child(settings)
    }
}
