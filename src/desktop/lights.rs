use super::*;
use Effect::*;
use device_core::Dimming;

const ALL: u16 = 0x0fff;
const EFFECTS: [(Effect, &str); 9] = [
    (Static, "静态"),
    (Spectrum, "光谱循环"),
    (Breathing, "呼吸"),
    (Wave, "波浪"),
    (Tide, "潮汐"),
    (Reactive, "响应"),
    (Fire, "火焰"),
    (Starlight, "星光"),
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
    pub(super) fn load_zone(&mut self, z: Zone, win: &mut Window, cx: &mut App) {
        self.lamp = z;
        self.effect_edited = false;
        self.level_edited = false;
        self.fields[Field::ZonePower as usize].set(z.brightness as u16, win, cx);
        self.first_color
            .update(cx, |i, cx| i.set_value(format!("{:06X}", z.color), win, cx));
        self.second_color.update(cx, |i, cx| {
            i.set_value(format!("{:06X}", z.second.unwrap_or(0x3870eb)), win, cx)
        });
    }

    fn select(&mut self, mask: u16, win: &mut Window, cx: &mut Context<Self>) {
        self.selected =
            if self.multiple && mask != ALL && self.selected != ALL && self.selected != mask {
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
        if matches!(
            zone.effect,
            Static | Tide | Reactive | Breathing | Starlight
        ) && !zone.random
        {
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

    fn zones(&self, cx: &mut Context<Self>) -> Div {
        let preview = self.draft(cx).ok().map(|l| l.frame(0.6, 0., 0.8));
        let single = self.selected.count_ones() == 1;
        let index = self.selected.trailing_zeros() as usize;
        let mut area = div().relative().w(px(196.)).h(px(266.)).child(
            img(self.mouse.clone())
                .absolute()
                .left(px(13.))
                .top(px(14.))
                .w(px(170.))
                .h(px(238.)),
        );
        let coords = [
            (101, 58),
            (39, 38),
            (35, 87),
            (15, 142),
            (13, 190),
            (45, 230),
            (94, 251),
            (144, 234),
            (176, 197),
            (180, 144),
            (168, 89),
            (161, 38),
        ];
        for (i, (x, y)) in coords.into_iter().enumerate() {
            let selected = self.selected & (1 << i) != 0;
            let label = if i == 0 {
                "滚轮".into()
            } else {
                format!("底灯 {i}")
            };
            let button = Button::new(("zone", i))
                .accessibility_label(label)
                .small()
                .compact()
                .w(px(29.))
                .h(px(29.))
                .rounded_full()
                .child(div().text_size(px(12.)).child(if i == 0 {
                    "滚".into()
                } else {
                    i.to_string()
                }));
            let button = if selected { button.primary() } else { button };
            let mut marker = div()
                .absolute()
                .left(px((x - 17) as f32))
                .top(px((y - 17) as f32))
                .rounded_full()
                .size(px(35.))
                .flex()
                .items_center()
                .justify_center();
            if let Some(frame) = &preview {
                let [r, g, b] = frame[i];
                marker = marker.bg(rgb(u32::from_be_bytes([0, r, g, b])));
            }
            area = area.child(marker.child(
                button.on_click(cx.listener(move |ui, _, win, cx| ui.select(1 << i, win, cx))),
            ));
        }
        column()
            .gap_3()
            .items_center()
            .child(area)
            .child(
                row()
                    .gap_2()
                    .child(
                        option("all", "全选", self.selected == ALL)
                            .small()
                            .on_click(cx.listener(|ui, _, w, cx| ui.select(ALL, w, cx))),
                    )
                    .child(
                        option("multi", "多选", self.multiple)
                            .small()
                            .on_click(cx.listener(|ui, _, _, cx| {
                                ui.multiple = !ui.multiple;
                                cx.notify()
                            })),
                    ),
            )
            .child(hint(format!("已选 {} / 12 区", self.selected.count_ones())))
            .when(single, |panel| {
                panel.child(
                    Button::new("preview")
                        .small()
                        .label(if self.state.preview_zone == Some(index) {
                            "预览中…"
                        } else {
                            "单区预览 3 秒"
                        })
                        .disabled(
                            self.pending
                                || preview.is_none()
                                || self.state.lights_hidden
                                || !self.state.values.brightness.is_some_and(|v| v > 0),
                        )
                        .on_click(cx.listener(move |ui, _, _, cx| {
                            if let Some(frame) = preview {
                                ui.submit(
                                    Command::Preview {
                                        index,
                                        color: frame[index],
                                    },
                                    cx,
                                )
                            }
                        })),
                )
            })
            .when(!single, |panel| panel.child(hint("选择一个灯区可预览")))
    }

    fn presets(&self, cx: &mut Context<Self>) -> Div {
        let mut options = row().gap_2().flex_wrap();
        for (i, (effect, name)) in EFFECTS.into_iter().enumerate() {
            options = options.child(
                option(("preset", i), name, self.lamp.effect == effect).on_click(cx.listener(
                    move |ui, _, _, cx| {
                        ui.effect_edited = true;
                        ui.lamp.effect = effect;
                        ui.lamp.random = false;
                        ui.lamp.second = (effect == Tide).then_some(0x3870eb);
                        ui.lamp.speed = 3;
                        ui.lamp.reverse = false;
                        cx.notify()
                    },
                )),
            );
        }
        let mut editor = column().flex_1().min_w_0().gap_3().child(options);
        let effect = self.lamp.effect;
        if matches!(effect, Breathing | Starlight | Tide) {
            let selected = if self.lamp.random {
                2
            } else {
                usize::from(effect == Tide || self.lamp.second.is_some())
            };
            editor = editor.child(
                row().gap_2().children(
                    ["单色", "双色", "随机"]
                        .into_iter()
                        .enumerate()
                        .skip(usize::from(effect == Tide))
                        .map(|(i, name)| {
                            option(("mode", i), name, i == selected)
                                .small()
                                .on_click(cx.listener(move |ui, _, _, cx| {
                                    ui.effect_edited = true;
                                    ui.lamp.random = i == 2;
                                    if effect != Tide {
                                        ui.lamp.second = (i == 1).then_some(0x3870eb);
                                    }
                                    cx.notify()
                                }))
                        }),
                ),
            );
        }
        if matches!(effect, Static | Reactive | Tide | Breathing | Starlight) && !self.lamp.random {
            let mut swatches = row().gap_2().flex_wrap();
            for (i, hex) in [
                0xff0000u32,
                0xff962e,
                0xffff00,
                0x35d6a0,
                0x47cfff,
                0x0000ff,
                0x994bef,
                0xffffff,
            ]
            .into_iter()
            .enumerate()
            {
                swatches = swatches.child(
                    Button::new(("swatch", i))
                        .ghost()
                        .accessibility_label(format!("主色 {hex:06X}"))
                        .small()
                        .compact()
                        .w(px(32.))
                        .child(
                            div()
                                .flex_shrink_0()
                                .rounded_full()
                                .size(px(20.))
                                .bg(rgb(hex))
                                .border_1()
                                .border_color(rgb(LINE)),
                        )
                        .on_click(cx.listener(move |ui, _, w, cx| {
                            ui.effect_edited = true;
                            ui.first_color
                                .update(cx, |v, cx| v.set_value(format!("{hex:06X}"), w, cx));
                            cx.notify()
                        })),
                );
            }
            let mut colors = row().gap_3().flex_wrap();
            for (i, input) in [&self.first_color, &self.second_color]
                .into_iter()
                .enumerate()
            {
                if i == 1 && self.lamp.second.is_none() {
                    continue;
                }
                colors = colors.child(
                    row()
                        .gap_2()
                        .child(
                            div()
                                .size(px(22.))
                                .rounded(px(5.))
                                .border_1()
                                .border_color(rgb(LINE))
                                .bg(rgb(color(input, cx).unwrap_or(0))),
                        )
                        .child(hint("#"))
                        .child(div().w(px(108.)).child(Input::new(input))),
                );
            }
            editor = editor.child(swatches).child(colors);
        }
        if matches!(effect, Wave | Tide) {
            editor = editor.child(row().gap_2().children(
                ["正向", "反向"].into_iter().enumerate().map(|(i, text)| {
                    option(("direction", i), text, self.lamp.reverse == (i == 1))
                        .small()
                        .on_click(cx.listener(move |ui, _, _, cx| {
                            ui.effect_edited = true;
                            ui.lamp.reverse = i == 1;
                            cx.notify()
                        }))
                }),
            ));
        }
        if effect != Static {
            let caption = match effect {
                Reactive => "持续时间",
                Audio => "强度",
                Starlight => "持续时间",
                _ => "速度",
            };
            editor = editor.child(
                row()
                    .gap_2()
                    .child(hint(caption))
                    .children((1usize..=5).map(|i| {
                        option(("speed", i), i.to_string(), self.lamp.speed == i as u8)
                            .small()
                            .on_click(cx.listener(move |ui, _, _, cx| {
                                ui.effect_edited = true;
                                ui.lamp.speed = i as u8;
                                cx.notify()
                            }))
                    })),
            );
        }
        let draft = self.draft(cx);
        let mixed = draft.as_ref().is_ok_and(|l| {
            let first = l.zones[self.selected.trailing_zeros() as usize];
            l.zones
                .iter()
                .enumerate()
                .any(|(i, z)| self.selected & (1 << i) != 0 && *z != first)
        });
        let background = draft.as_ref().is_ok_and(|l| !l.native());
        let note = if let Err(e) = &draft {
            e.as_str()
        } else if background {
            "由后台驱动，退出后恢复设备灯效"
        } else {
            "由设备运行"
        };
        editor
            .child(self.number(Field::ZonePower, "分区亮度", "%"))
            .when(mixed, |v| {
                v.child(hint("选区设置不同，仅调整亮度会保留各区灯效。"))
            })
            .child(
                row()
                    .justify_between()
                    .gap_2()
                    .flex_wrap()
                    .child(hint(note.to_owned()))
                    .child(
                        Button::new("apply-lights")
                            .primary()
                            .label("应用到选区")
                            .disabled(
                                self.pending
                                    || draft.is_err()
                                    || self.state.lights_hidden
                                    || self.state.values.brightness == Some(0),
                            )
                            .on_click(cx.listener(move |ui, _, _, cx| match ui.draft(cx) {
                                Ok(l) => ui.submit(Command::Lights(Box::new(l)), cx),
                                Err(e) => {
                                    ui.message = Err(e);
                                    cx.notify()
                                }
                            })),
                    ),
            )
    }

    pub(super) fn lights(&self, cx: &mut Context<Self>) -> Div {
        let on = self.state.values.brightness.is_some_and(|b| b > 0);
        let mut body = column().gap_4().when(self.state.lights_hidden, |v| {
            v.child(hint("自动熄灯中，唤醒后恢复当前设置。"))
        });
        if self.state.values.brightness.is_some() {
            let target = if on {
                0
            } else {
                self.state.preferences.last_brightness
            };
            body = body.child(
                group()
                    .child(
                        row()
                            .justify_between()
                            .child(title("鼠标灯光"))
                            .child(self.toggle(
                                "灯光开关",
                                on,
                                Command::Apply(Setting::Brightness(target)),
                                cx,
                            )),
                    )
                    .child(self.number(Field::Brightness, "总亮度", "%")),
            );
        }
        body = body.child(
            group().child(
                row()
                    .items_start()
                    .gap_6()
                    .child(self.zones(cx))
                    .child(self.presets(cx)),
            ),
        );
        let mut prefs = self.state.preferences.clone();
        prefs.display_off = !prefs.display_off;
        let mut rules = group()
            .child(title("自动调节"))
            .child(pair(
                "熄屏时关闭灯光",
                "显示器重新亮起后恢复",
                self.toggle(
                    "熄屏关灯",
                    !prefs.display_off,
                    Command::Preferences(prefs),
                    cx,
                ),
            ))
            .child(self.number(Field::Idle, "闲置后熄灯", "分钟"))
            .child(hint("设为 0 可关闭闲置熄灯。"));
        if let Some(dim) = &self.state.values.dimming {
            rules = rules.child(rule()).child(
                row().justify_between().child("无线智能调光").child(
                    row().gap_2().children(
                        [Dimming::Off, Dimming::Dark, Dimming::Quarter, Dimming::Half]
                            .into_iter()
                            .enumerate()
                            .map(|(i, value)| {
                                option(("dim", i), ["关闭", "0%", "25%", "50%"][i], dim == &value)
                                    .disabled(self.pending)
                                    .on_click(cx.listener(move |ui, _, _, cx| {
                                        ui.submit(
                                            Command::Apply(Setting::Dimming(value.clone())),
                                            cx,
                                        )
                                    }))
                            }),
                    ),
                ),
            );
        }
        body.child(rules)
    }
}
