use Field::*;
use device_core::{Dpi, StageEdit};

use super::*;

pub(super) const POLLING_RATES: [u16; 3] = [125, 500, 1000];

#[derive(Clone, Copy, PartialEq, Eq)]
enum StageIndex {
    Enabled(usize),
    Paused(usize),
}

pub(super) struct NumberField {
    slider:  Entity<SliderState>,
    input:   Entity<InputState>,
    editing: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    X,
    Y,
    TempX,
    TempY,
    Brightness,
    Sleep,
    Low,
    Alert,
    Idle,
}

impl Field {
    pub const ALL: [Self; 9] = [X, Y, TempX, TempY, Brightness, Sleep, Low, Alert, Idle];

    pub fn get(self, state: &Snapshot) -> Option<u16> {
        match self {
            X | Y | TempX | TempY => None,
            Brightness => state.values.brightness.map(u16::from),
            Sleep => state.values.sleep_minutes,
            Low => state.values.low_power.map(u16::from),
            Alert => Some(state.preferences.low_alert as u16),
            Idle => Some(state.preferences.lights_idle as u16),
        }
    }

    fn limits(self) -> (u16, u16, u16) {
        match self {
            X | Y | TempX | TempY => (100, 35000, 1),
            Sleep => (1, 15, 1),
            Low => (5, 100, 5),
            Idle => (0, 15, 1),
            _ => (0, 100, 1),
        }
    }

    fn accepts(self, value: u16) -> bool {
        let (min, max, step) = self.limits();
        (min..=max).contains(&value) && (value - min).is_multiple_of(step)
    }

    pub fn create(self, window: &mut Window, cx: &mut Context<Periph>) -> NumberField {
        let (min, max, step) = self.limits();
        let dpi = matches!(self, X | Y | TempX | TempY);
        let slider = cx.new(|_| {
            SliderState::new()
                .min(min as f32)
                .max(max as f32)
                .step(step as f32)
                .mapping(
                    if dpi {
                        ValueMapping::Logarithmic
                    } else {
                        ValueMapping::Linear
                    },
                )
                .default_value(min as f32)
        });
        cx.subscribe(&slider, move |ui, _, event, cx| {
            if ui.pending {
                return;
            }
            match event {
                SliderEvent::Change(_) => {
                    ui.fields[self as usize].editing = false;
                    cx.notify();
                },
                SliderEvent::Release(_) if !dpi => ui.commit_number(self, cx),
                _ => {},
            }
        })
        .detach();
        let input = cx.new(|cx| {
            let mut input = InputState::new(window, cx);
            input.set_text_align(TextAlign::Right, cx);
            input
        });
        cx.subscribe_in(&input, window, move |ui, _, event: &InputEvent, window, cx| {
            if !ui.fields[self as usize].editing {
                return;
            }
            let enter = matches!(event, InputEvent::PressEnter { .. });
            if enter || matches!(event, InputEvent::Blur) {
                let value = ui.read(self, cx);
                if enter && let Err(error) = &value {
                    ui.message = Err(error.clone());
                    cx.notify();
                    return;
                }
                ui.fields[self as usize].editing = false;
                if enter {
                    window.focus_next(cx);
                }
                if !ui.pending
                    && let Ok(value) = value
                {
                    let changed = ui.fields[self as usize].slider.read(cx).value().start() != f32::from(value);
                    ui.set_number(self, value, window, cx);
                    if !matches!(self, X | Y) && (enter || (!dpi && changed)) {
                        ui.commit_number(self, cx);
                    }
                }
            }
            cx.notify();
        })
        .detach();
        NumberField {
            slider,
            input,
            editing: false,
        }
    }
}

pub(super) fn switch_line(name: &'static str, toggle: gpui::base::Switch, cx: &App) -> Div {
    row()
        .justify_between()
        .py(px(6.))
        .child(
            div()
                .text_color(ThemeManager::current(cx).colors.text_muted)
                .child(name),
        )
        .child(toggle)
}

impl Periph {
    pub(super) fn number(&self, field: Field, name: &'static str, suffix: &'static str, cx: &Context<Self>) -> Div {
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let control = &self.fields[field as usize];
        let disabled = self.pending
            || match field {
                TempX | TempY => !self.temporary_dpi,
                X | Y => matches!(self.selected_stage(), Some((_, _, StageIndex::Paused(_)))),
                _ => false,
            };
        let value = control.slider.read(cx).value().start() as u16;
        let label = match (field, value) {
            (Idle | Alert, 0) => "关闭".to_owned(),
            _ if suffix.is_empty() => value.to_string(),
            _ if suffix == "%" => format!("{value}%"),
            _ => format!("{value} {suffix}"),
        };
        let readout = if control.editing {
            div().relative().w(px(92.)).h(px(20.)).child(
                div().absolute().w_full().top(px(-7.)).child(
                    TextInput::new(&control.input)
                        .surface(Surface::Inverse)
                        .disabled(disabled)
                        .invalid(self.read(field, cx).is_err()),
                ),
            )
        } else {
            div().child(
                gpui::base::Button::new(("value", field as usize))
                    .debug_selector(|| format!("{name}-value"))
                    .accessibility_label(format!("{name}，{label}，点击输入数值"))
                    .disabled(disabled)
                    .h(px(20.))
                    .min_w(px(48.))
                    .font_family(theme.typography.mono_family.clone())
                    .when(matches!(field, X | Y | TempX | TempY), |el| {
                        el.font_weight(FontWeight::SEMIBOLD)
                    })
                    .justify_end()
                    .rounded(px(4.))
                    .when(!disabled, |el| {
                        el.cursor_text()
                            .hover(|s| s.bg(c.surface_hover))
                            .focus_visible(|s| s.shadow(theme.metrics.focus_ring(c.focus)))
                    })
                    .on_click(cx.listener(move |ui, _, window, cx| {
                        let control = &mut ui.fields[field as usize];
                        control.editing = true;
                        control.input.update(cx, |input, cx| {
                            input.set_value(value.to_string(), window, cx);
                            input.focus(window, cx);
                            input.select_all(window, cx);
                        });
                        cx.notify();
                    }))
                    .child(label),
            )
        };
        let caption = name.strip_prefix("临时 ").unwrap_or(name);
        slider_row(
            caption,
            readout,
            Slider::new(&control.slider, name).disabled(disabled),
            cx,
        )
        .debug_selector(|| name.to_owned())
        .w_full()
    }

    pub(super) fn read(&self, field: Field, cx: &App) -> Result<u16, String> {
        let control = &self.fields[field as usize];
        if !control.editing {
            return Ok(control.slider.read(cx).value().start() as u16);
        }
        let (min, max, step) = field.limits();
        control
            .input
            .read(cx)
            .value()
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|&v| field.accepts(v))
            .ok_or_else(|| format!("请输入 {min}～{max} 的整数，步长 {step}"))
    }

    pub(super) fn set_number(&self, field: Field, value: u16, window: &mut Window, cx: &mut App) {
        if !field.accepts(value) {
            return;
        }
        let control = &self.fields[field as usize];
        control
            .slider
            .update(cx, |state, cx| state.set_value(value as f32, window, cx));
        if control.editing {
            control
                .input
                .update(cx, |input, cx| input.set_value(value.to_string(), window, cx));
        }
    }

    fn read_dpi(&self, temporary: bool, cx: &App) -> Option<Dpi> {
        let (x_field, y_field) = if temporary { (TempX, TempY) } else { (X, Y) };
        let x = self.read(x_field, cx).ok()?;
        let y = if self.linked { x } else { self.read(y_field, cx).ok()? };
        Some(Dpi { x, y })
    }

    fn commit_number(&mut self, field: Field, cx: &mut Context<Self>) {
        let value = match self.read(field, cx) {
            Ok(value) => value,
            Err(error) => {
                self.message = Err(error);
                cx.notify();
                return;
            },
        };
        if field.get(&self.state) == Some(value) {
            return;
        }
        let command = match field {
            X | Y | TempX | TempY => {
                let temporary = matches!(field, TempX | TempY);
                let Some(dpi) = self.read_dpi(temporary, cx) else {
                    self.message = Err("DPI 必须是 100～35000 的整数".into());
                    cx.notify();
                    return;
                };
                if temporary && self.temporary_dpi {
                    self.submit(Command::Apply(Setting::Dpi(dpi)), cx);
                } else if !temporary
                    && let Some((_, saved, StageIndex::Enabled(index))) = self.selected_stage()
                    && dpi != saved
                {
                    self.edit_stages(StageEdit::Update(index, dpi), cx);
                }
                return;
            },
            Brightness => Command::Apply(Setting::Brightness(value as u8)),
            Low => Command::Apply(Setting::LowPower(value as u8)),
            Sleep => Command::Apply(Setting::Sleep(value)),
            Alert | Idle => {
                let mut prefs = self.state.preferences.clone();
                if field == Alert {
                    prefs.low_alert = value as u8;
                } else {
                    prefs.lights_idle = value as u8;
                }
                Command::Preferences(prefs)
            },
        };
        self.submit(command, cx);
    }

    fn stage_slots(&self) -> Vec<(Dpi, StageIndex)> {
        let Some(stages) = &self.state.values.stages else {
            return Vec::new();
        };
        let mut slots = Vec::with_capacity(5);
        slots.extend(
            stages
                .values
                .iter()
                .enumerate()
                .map(|(i, &dpi)| (dpi, StageIndex::Enabled(i))),
        );
        for (i, paused) in self.state.preferences.disabled_stages.iter().enumerate() {
            slots.insert(paused.slot.min(slots.len()), (paused.dpi, StageIndex::Paused(i)));
        }
        slots
    }

    fn selected_stage(&self) -> Option<(usize, Dpi, StageIndex)> {
        let stages = self.state.values.stages.as_ref()?;
        let slots = self.stage_slots();
        let slot = self.edit_stage.filter(|&i| i < slots.len()).or_else(|| {
            slots
                .iter()
                .position(|&(_, target)| target == StageIndex::Enabled(stages.active))
        })?;
        let (dpi, index) = slots[slot];
        Some((slot, dpi, index))
    }

    fn default_linked(&self, selected: Option<Dpi>) -> bool {
        selected
            .into_iter()
            .chain(self.state.values.dpi)
            .all(|dpi| dpi.x == dpi.y)
    }

    fn load_stage(&mut self, window: &mut Window, cx: &mut App) {
        let selected = self.selected_stage().map(|(_, dpi, _)| dpi);
        self.linked = self.default_linked(selected);
        if let Some(dpi) = selected {
            self.set_number(X, dpi.x, window, cx);
            self.set_number(Y, dpi.y, window, cx);
        }
    }

    pub(super) fn load_dpi(&mut self, window: &mut Window, cx: &mut App) {
        self.load_stage(window, cx);
        let values = &self.state.values;
        let stage = values.stages.as_ref().and_then(|s| s.values.get(s.active)).copied();
        self.temporary_dpi = values.dpi.is_some() && values.dpi != stage;
        if let Some(dpi) = values.dpi {
            self.set_number(TempX, dpi.x, window, cx);
            self.set_number(TempY, dpi.y, window, cx);
        }
    }

    fn edit_stages(&mut self, edit: StageEdit, cx: &mut Context<Self>) {
        if let Some(expected) = self.state.values.stages.clone() {
            self.submit(Command::EditStages { expected, edit }, cx)
        }
    }

    fn toggle(&self, name: &'static str, on: bool, command: Command, cx: &Context<Self>) -> gpui::base::Switch {
        switch(
            name,
            name,
            on,
            self.pending,
            cx.listener(move |ui, _, _, cx| ui.submit(command.clone(), cx)),
        )
    }

    pub(super) fn stage_choices(&self, compact: bool, cx: &Context<Self>) -> Div {
        let theme = ThemeManager::current(cx);
        let m = &theme.metrics;
        let c = theme.colors;
        let ty = &theme.typography;
        let Some(stages) = &self.state.values.stages else {
            return row();
        };
        let slots = self.stage_slots();
        let selection = self.edit_stage.filter(|&i| !compact && i < slots.len());
        let mut bar = row()
            .min_w_0()
            .max_w_full()
            .when(!compact, |el| el.w_full())
            .gap(if compact { m.spacing.sm } else { px(10.) })
            .when(compact, |el| el.flex_wrap());
        for (slot, (dpi, index)) in slots.into_iter().enumerate() {
            let current = index == StageIndex::Enabled(stages.active);
            let active = selection.map_or(current, |i| i == slot);
            let paused = matches!(index, StageIndex::Paused(_));
            let disabled = self.pending;
            let name = if current {
                format!("档 {} · 使用中", slot + 1)
            } else {
                format!("档 {}", slot + 1)
            };
            let id = ("stage", slot);
            let button = if compact {
                pill(id, dpi.to_string(), active, disabled, cx)
            } else {
                gpui::base::Button::new(id)
                    .debug_selector(|| format!("stage-{slot}"))
                    .aria_toggled(active.into())
                    .disabled(disabled)
                    .text_color(if active { c.on_accent } else { c.text })
                    .bg(if active { c.accent } else { rgb(0x151518).into() })
                    .border(m.border)
                    .border_color(if active { c.accent } else { c.rule })
                    .when(paused, |el| el.border_dashed())
                    .when(!disabled, |el| {
                        el.cursor_pointer()
                            .focus_visible(|s| s.shadow(m.focus_ring(c.focus)))
                            .hover(|s| {
                                if active {
                                    s.bg(c.accent_hover)
                                } else {
                                    s.bg(c.surface_muted).border_color(c.border)
                                }
                            })
                    })
                    .flex_1()
                    .min_w_0()
                    .flex_col()
                    .items_start()
                    .gap(m.spacing.sm)
                    .rounded(m.radius.md)
                    .py(px(14.))
                    .px(px(12.))
                    .child(
                        div()
                            .opacity(0.65)
                            .text_size(ty.hint.size)
                            .line_height(px(16.5))
                            .child(name.clone()),
                    )
                    .child(
                        div()
                            .max_w_full()
                            .truncate()
                            .font_weight(ty.bold)
                            .text_size(if dpi.x == dpi.y { px(20.) } else { ty.caption.size })
                            .line_height(px(23.))
                            .child(dpi.to_string()),
                    )
            };
            let action = if paused {
                "查看已停用的"
            } else if compact {
                "切换到"
            } else {
                "编辑"
            };
            let button = button
                .font_family(ty.mono_family.clone())
                .accessibility_label(format!("{action}{name}，{dpi} DPI"))
                .when((paused && !active) || disabled, |el| {
                    el.opacity(if compact { 0.35 } else { 0.38 })
                })
                .on_click(cx.listener(move |ui, _, window, cx| {
                    cx.stop_propagation();
                    if compact && let StageIndex::Enabled(i) = index {
                        ui.edit_stages(StageEdit::Select(i), cx);
                    } else if !active {
                        ui.edit_stage = Some(slot);
                        ui.load_stage(window, cx);
                        if compact {
                            ui.navigate(1, window, cx);
                        }
                        cx.notify();
                    }
                }));
            bar = bar.child(button);
        }
        bar
    }

    pub(super) fn performance(&self, cx: &Context<Self>) -> Div {
        let theme = ThemeManager::current(cx);
        let values = &self.state.values;
        let mut page = column().gap(CARD_GAP);
        let selected = self.selected_stage();
        let paused = matches!(selected, Some((_, _, StageIndex::Paused(_))));
        let split = switch_line(
            "独立 X / Y 轴",
            switch(
                "split-dpi",
                "独立 X / Y 轴",
                !self.linked,
                self.pending || paused,
                cx.listener(|ui, &split, window, cx| {
                    if split {
                        for (x, y) in [(X, Y), (TempX, TempY)] {
                            if let Ok(value) = ui.read(x, cx) {
                                ui.set_number(y, value, window, cx);
                            }
                        }
                    }
                    ui.linked = !split;
                    cx.notify();
                }),
            ),
            cx,
        );
        let mut split = Some(split);
        if let Some(stages) = &values.stages
            && let Some((slot, saved, index)) = selected
        {
            let draft = self.read_dpi(false, cx);
            let unchanged = draft == Some(saved);
            let can_reset = !unchanged || self.linked != self.default_linked(Some(saved));
            let (edit, blocked) = match index {
                StageIndex::Paused(i) => (StageEdit::Enable(i), stages.values.len() >= 5),
                StageIndex::Enabled(i) if i == stages.active => (StageEdit::Disable, stages.values.len() <= 1),
                StageIndex::Enabled(i) => (StageEdit::DisableAt(i), false),
            };
            let enabled = switch(
                "stage-enabled",
                "启用",
                !paused,
                self.pending || blocked,
                cx.listener(move |ui, _, _, cx| {
                    ui.edit_stage = Some(slot);
                    ui.edit_stages(edit, cx);
                }),
            );
            page = page.child(
                section("DPI 档位表")
                    .action(
                        hint("100 ～ 35000 DPI", cx)
                            .text_color(theme.colors.on_inverse_muted)
                            .font_family(theme.typography.mono_family.clone()),
                    )
                    .child(self.stage_choices(false, cx))
                    .child(switch_line("启用", enabled, cx).mt(px(4.)))
                    .children(split.take())
                    .child(self.number(X, if self.linked { "DPI" } else { "X 轴 DPI" }, "", cx))
                    .when(!self.linked, |el| el.child(self.number(Y, "Y 轴 DPI", "", cx)))
                    .child(
                        row()
                            .justify_end()
                            .gap(px(8.))
                            .child(
                                action_button("cancel-dpi", "取消")
                                    .disabled(self.pending || paused || !can_reset)
                                    .on_click(cx.listener(|ui, _, window, cx| {
                                        ui.load_stage(window, cx);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                primary_button("apply-dpi", "保存")
                                    .disabled(self.pending || paused || draft.is_none() || unchanged)
                                    .on_click(cx.listener(|ui, _, _, cx| ui.commit_number(X, cx))),
                            ),
                    ),
            );
        }
        let mut lower = row().items_stretch().gap(CARD_GAP);
        if values.dpi.is_some() {
            let temp = section("临时 DPI")
                .flex_1()
                .when(values.stages.is_some(), |el| {
                    el.action(switch(
                        "temporary-dpi",
                        "临时 DPI",
                        self.temporary_dpi,
                        self.pending,
                        cx.listener(|ui, &on, window, cx| {
                            if on {
                                ui.temporary_dpi = true;
                            } else if let Some(stages) = &ui.state.values.stages {
                                if stages.values.get(stages.active) != ui.state.values.dpi.as_ref() {
                                    ui.edit_stages(StageEdit::Select(stages.active), cx);
                                } else {
                                    ui.load_dpi(window, cx);
                                }
                            }
                            cx.notify();
                        }),
                    ))
                })
                .children(split)
                .child(self.number(TempX, if self.linked { "临时 DPI" } else { "临时 X 轴 DPI" }, "", cx))
                .when(!self.linked, |el| el.child(self.number(TempY, "临时 Y 轴 DPI", "", cx)))
                .when(self.temporary_dpi, |el| {
                    el.child(
                        row().justify_end().child(
                            action_button("apply-temporary", "应用临时 DPI")
                                .disabled(self.pending)
                                .on_click(cx.listener(|ui, _, _, cx| ui.commit_number(TempX, cx))),
                        ),
                    )
                })
                .child(hint(
                    if values.stages.is_some() {
                        "不修改档位设置，关闭后恢复当前档位的 DPI。"
                    } else {
                        "仅调整当前灵敏度，不修改档位设置。"
                    },
                    cx,
                ));
            lower = lower.child(temp);
        }
        if let Some(hz) = values.polling {
            lower = lower.child(
                section("无线轮询率").flex_1().child(
                    Segmented::new("polling", hz)
                        .label("轮询率")
                        .full_width(true)
                        .rounded(px(8.))
                        .font_family(theme.typography.mono_family.clone())
                        .options(POLLING_RATES.map(|rate| (format!("{rate} Hz"), rate)))
                        .disabled(self.pending)
                        .on_change(
                            cx.listener(|ui, &rate, _, cx| ui.submit(Command::Apply(Setting::Polling(rate)), cx)),
                        ),
                ),
            );
        }
        page.when(values.dpi.is_some() || values.polling.is_some(), |el| el.child(lower))
    }

    pub(super) fn scroll(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let values = &self.state.values;
        let mut page = column().gap(CARD_GAP);
        if let Some(free) = values.free_spin {
            let modes = Segmented::new("scroll-mode", free)
                .label("滚轮模式")
                .rounded(px(8.))
                .option("触觉滚动", false)
                .option("自由滚动", true)
                .full_width(true)
                .disabled(self.pending)
                .on_change(cx.listener(|ui, &on, _, cx| ui.submit(Command::Apply(Setting::FreeSpin(on)), cx)));
            page = page.child(section("滚轮模式").child(modes).child(hint(
                "触觉滚动有段落感，方便逐格操作。自由滚动阻力小，适合快速浏览长页面。",
                cx,
            )));
        }
        let mut levels = row().items_stretch().gap(CARD_GAP);
        for (smart, name, enabled, level) in [
            (true, "智能滚动", values.smart, values.smart_level),
            (false, "滚动加速", values.acceleration, values.acceleration_level),
        ] {
            let Some(on) = enabled else { continue };
            let setting = if smart {
                Setting::Smart(!on)
            } else {
                Setting::Acceleration(!on)
            };
            let mut card = section(name)
                .flex_1()
                .action(self.toggle(name, on, Command::Apply(setting), cx));
            if let Some(current) = level {
                let id = ElementId::from(("scroll-level", smart as usize));
                let label = if smart { "切换灵敏度" } else { "加速倍率" };
                let mono = ThemeManager::current(cx).typography.mono_family.clone();
                let buttons = (1..=5)
                    .map(|level| {
                        let active = on && current == level;
                        let key = (id.clone(), format!("segment-{}", level - 1));
                        chip(key, format!("档 {level}"), active, !on || self.pending, cx)
                            .font_family(mono.clone())
                            .tab_stop(active)
                            .flex_1()
                            .min_w_0()
                            .px(px(2.))
                            .on_click(cx.listener(move |ui, _, _, cx| {
                                if !active {
                                    let action = if smart {
                                        Setting::SmartLevel(level)
                                    } else {
                                        Setting::AccelerationLevel(level)
                                    };
                                    ui.submit(Command::Apply(action), cx)
                                }
                            }))
                    })
                    .collect::<Vec<_>>();
                card = card.child(choice_group(id, label, buttons, window, cx).gap(px(8.)));
            }
            let description = if smart {
                "快速拨动时自由滚动，减速后恢复触觉滚动。"
            } else {
                "滚轮转得越快，页面滚动的距离越长。"
            };
            levels = levels.child(card.child(hint(description, cx)));
        }
        page.when(values.smart.is_some() || values.acceleration.is_some(), |el| {
            el.child(levels)
        })
    }

    pub(super) fn power(&self, cx: &Context<Self>) -> Div {
        let values = &self.state.values;
        let battery = section("电量")
            .when_some(values.updated, |card, stamp| {
                card.action(hint(format!("更新于 {}", local_time(stamp)), cx))
            })
            .child(self.battery_meter(cx));
        let mut full = self.state.preferences.clone();
        full.full_alert = !full.full_alert;
        let mut display = self.state.preferences.clone();
        display.display_off = !display.display_off;
        let wireless = section("无线休眠与低能耗")
            .flex_1()
            .when(values.sleep_minutes.is_some(), |el| {
                el.child(self.number(Sleep, "无线休眠", "分钟", cx))
            })
            .when(values.low_power.is_some(), |el| {
                el.child(self.number(Low, "硬件低能耗阈值", "%", cx))
            })
            .child(self.number(Alert, "低电量提醒", "%", cx))
            .child(switch_line(
                "充满提醒",
                self.toggle("充满提醒", !full.full_alert, Command::Preferences(full), cx),
                cx,
            ));
        let lighting = section("灯光节能")
            .flex_1()
            .child(self.number(Idle, "闲置熄灯", "分钟", cx))
            .child(switch_line(
                "熄屏同步熄灯",
                self.toggle("熄屏同步熄灯", !display.display_off, Command::Preferences(display), cx),
                cx,
            ));
        column()
            .gap(CARD_GAP)
            .child(battery)
            .child(row().items_stretch().gap(CARD_GAP).child(wireless).child(lighting))
    }
}
