use Field::*;
use device_core::{Dpi, StageEdit};

use super::*;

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
    ZonePower,
}

impl Field {
    pub const ALL: [Self; 10] = [X, Y, TempX, TempY, Brightness, Sleep, Low, Alert, Idle, ZonePower];

    pub fn get(self, state: &Snapshot) -> Option<u16> {
        match self {
            X | Y | TempX | TempY | ZonePower => None,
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

    pub fn create(self, window: &mut Window, cx: &mut Context<Center>) -> Entity<NumberSliderState> {
        let (min, max, step) = self.limits();
        let dpi = matches!(self, X | Y | TempX | TempY);
        let slider = SliderState::new()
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
            .default_value(if self == ZonePower { 100. } else { min as f32 });
        let field = cx.new(|cx| NumberSliderState::new(slider, window, cx));
        cx.subscribe(&field, move |ui, _, event: &NumberSliderEvent, cx| {
            if ui.pending {
                return;
            }
            match event {
                NumberSliderEvent::Change(_) if self == ZonePower => {
                    ui.level_edited = true;
                    cx.notify();
                },
                NumberSliderEvent::Release(_) if !dpi && self != ZonePower => ui.commit_number(self, cx),
                NumberSliderEvent::PressEnter(_) if self != ZonePower => ui.commit_number(self, cx),
                NumberSliderEvent::Invalid => {
                    ui.message = Err(format!("请输入 {min}～{max} 的整数，步长 {step}"));
                    cx.notify();
                },
                _ => {},
            }
        })
        .detach();
        field
    }
}

impl Center {
    pub(super) fn number(&self, field: Field, name: &'static str, suffix: &'static str) -> Div {
        column().w_full().min_w_0().gap(px(5.)).child(name).child(
            NumberSlider::new(&self.fields[field as usize], name)
                .suffix(suffix)
                .disabled(self.pending || (matches!(field, TempX | TempY) && !self.temporary_dpi)),
        )
    }

    pub(super) fn read(&self, field: Field, cx: &App) -> Result<u16, String> {
        self.fields[field as usize]
            .read(cx)
            .value(cx)
            .map(|value| value as u16)
            .ok_or_else(|| {
                let (min, max, step) = field.limits();
                format!("请输入 {min}～{max} 的整数，步长 {step}")
            })
    }

    pub(super) fn set_number(&self, field: Field, value: u16, window: &mut Window, cx: &mut App) {
        self.fields[field as usize].update(cx, |state, cx| state.set_value(value as f32, window, cx));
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
                let (x_field, y_field) = if temporary { (TempX, TempY) } else { (X, Y) };
                let x = self.read(x_field, cx);
                let y = if self.linked { x.clone() } else { self.read(y_field, cx) };
                let (Ok(x), Ok(y)) = (x, y) else {
                    self.message = Err("DPI 必须是 100～35000 的整数".into());
                    cx.notify();
                    return;
                };
                let dpi = Dpi { x, y };
                if temporary && self.temporary_dpi {
                    self.submit(Command::Apply(Setting::Dpi(dpi)), cx);
                } else if !temporary && let Some(stages) = &self.state.values.stages {
                    self.edit_stages(StageEdit::Update(stages.active, dpi), cx);
                }
                return;
            },
            ZonePower => return,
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

    pub(super) fn load_dpi(&mut self, window: &mut Window, cx: &mut App) {
        let values = &self.state.values;
        let stage = values.stages.as_ref().and_then(|s| s.values.get(s.active)).copied();
        self.temporary_dpi = values.dpi.is_some() && values.dpi != stage;
        self.linked = stage.into_iter().chain(values.dpi).all(|dpi| dpi.x == dpi.y);
        if let Some(dpi) = stage {
            self.set_number(X, dpi.x, window, cx);
            self.set_number(Y, dpi.y, window, cx);
        }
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

    pub(super) fn toggle(&self, name: &'static str, on: bool, command: Command, cx: &Context<Self>) -> Toggle {
        Toggle::switch(name, name)
            .checked(on)
            .disabled(self.pending)
            .on_change(cx.listener(move |ui, _, _, cx| ui.submit(command.clone(), cx)))
    }

    pub(super) fn stage_choices(&self, compact: bool, cx: &Context<Self>) -> Div {
        let theme = ThemeManager::current(cx);
        let m = &theme.metrics;
        let c = theme.colors;
        let ty = &theme.typography;
        let Some(stages) = &self.state.values.stages else {
            return row();
        };
        let mut slots: Vec<_> = stages
            .values
            .iter()
            .enumerate()
            .map(|(i, dpi)| (*dpi, StageEdit::Select(i)))
            .collect();
        for (i, paused) in self.state.preferences.disabled_stages.iter().enumerate() {
            slots.insert(paused.slot.min(slots.len()), (paused.dpi, StageEdit::Enable(i)));
        }
        let mut bar = row()
            .min_w_0()
            .max_w_full()
            .when(!compact, |el| el.w_full())
            .gap(if compact { m.spacing.sm } else { px(10.) })
            .when(compact, |el| el.flex_wrap());
        for (slot, (dpi, edit)) in slots.into_iter().enumerate() {
            let active = matches!(edit, StageEdit::Select(i) if i == stages.active);
            let paused = matches!(edit, StageEdit::Enable(_));
            let disabled = self.pending || (paused && stages.values.len() >= 5);
            let name = if paused {
                format!("恢复档 {}", slot + 1)
            } else {
                format!("档 {}", slot + 1)
            };
            let button = gpui::base::Button::new(("stage", slot))
                .debug_selector(|| format!("stage-{slot}"))
                .accessibility_label(format!("{name}，{dpi} DPI"))
                .aria_toggled(active.into())
                .disabled(disabled)
                .font_family(ty.mono_family.clone())
                .text_color(if active { c.on_accent } else { c.text })
                .bg(if active { c.accent } else { c.surface_muted })
                .border(m.border)
                .border_color(if active { c.accent } else { c.rule })
                .when(paused || disabled, |el| el.opacity(theme.elevation.disabled_opacity))
                .when(!disabled, |el| {
                    el.cursor_pointer()
                        .focus_visible(|s| s.shadow(m.focus_ring(c.focus)))
                        .hover(|s| s.bg(if active { c.accent_hover } else { c.surface_hover }).opacity(1.))
                })
                .when(compact, |el| {
                    el.rounded_full()
                        .px(m.spacing.md)
                        .h(m.control_height_sm)
                        .text_size(ty.caption.size)
                        .child(dpi.to_string())
                })
                .when(!compact, |el| {
                    el.flex_1()
                        .min_w_0()
                        .flex_col()
                        .items_start()
                        .gap(m.spacing.sm)
                        .rounded(m.radius.md)
                        .py(px(14.))
                        .px(m.spacing.lg)
                        .child(div().opacity(0.65).text_size(ty.hint.size).child(name))
                        .child(
                            div()
                                .max_w_full()
                                .truncate()
                                .font_weight(ty.bold)
                                .text_size(if dpi.x == dpi.y { px(20.) } else { ty.caption.size })
                                .line_height(px(23.))
                                .child(dpi.to_string()),
                        )
                })
                .on_click(cx.listener(move |ui, _, _, cx| {
                    cx.stop_propagation();
                    ui.edit_stages(edit, cx)
                }));
            bar = bar.child(button);
        }
        bar
    }

    pub(super) fn polling_choices(&self, hz: u16, cx: &Context<Self>) -> Segmented<u16> {
        Segmented::new("polling", hz)
            .label("轮询率")
            .options([125, 500, 1000].map(|rate| (format!("{rate} Hz"), rate)))
            .disabled(self.pending)
            .on_change(cx.listener(|ui, &rate, _, cx| {
                cx.stop_propagation();
                ui.submit(Command::Apply(Setting::Polling(rate)), cx)
            }))
    }

    pub(super) fn performance(&self, cx: &Context<Self>) -> Div {
        let theme = ThemeManager::current(cx);
        let m = &theme.metrics;
        let values = &self.state.values;
        let mut page = column().gap(px(14.));
        let split = SettingRow::new(
            "独立 X / Y 轴",
            Toggle::switch("split-dpi", "独立 X / Y 轴")
                .checked(!self.linked)
                .disabled(self.pending)
                .on_change(cx.listener(|ui, &split, window, cx| {
                    if split {
                        for (x, y) in [(X, Y), (TempX, TempY)] {
                            if let Ok(value) = ui.read(x, cx) {
                                ui.set_number(y, value, window, cx);
                            }
                        }
                    }
                    ui.linked = !split;
                    cx.notify();
                })),
        );
        let mut split = Some(split);
        if let Some(stages) = &values.stages
            && let Some(&current) = stages.values.get(stages.active)
        {
            let total = stages.values.len() + self.state.preferences.disabled_stages.len();
            let more = values.dpi.unwrap_or(current);
            page = page.child(
                Section::new("DPI 档位表")
                    .action(hint("100 ～ 35000 DPI", cx).font_family(theme.typography.mono_family.clone()))
                    .child(self.stage_choices(false, cx))
                    .children(split.take())
                    .child(self.number(X, if self.linked { "当前档 DPI" } else { "X 轴 DPI" }, "DPI"))
                    .when(!self.linked, |el| el.child(self.number(Y, "Y 轴 DPI", "DPI")))
                    .child(
                        row()
                            .gap(m.spacing.md)
                            .flex_wrap()
                            .child(
                                Button::new("less")
                                    .label("停用当前档")
                                    .size(ButtonSize::Small)
                                    .disabled(self.pending || stages.values.len() == 1)
                                    .on_click(cx.listener(|ui, _, _, cx| ui.edit_stages(StageEdit::Disable, cx))),
                            )
                            .child(
                                Button::new("more")
                                    .label("添加档位")
                                    .size(ButtonSize::Small)
                                    .disabled(self.pending || total >= 5)
                                    .on_click(
                                        cx.listener(move |ui, _, _, cx| ui.edit_stages(StageEdit::Add(more), cx)),
                                    ),
                            )
                            .child(div().flex_1())
                            .child(
                                Button::new("apply-dpi")
                                    .label("保存当前档")
                                    .size(ButtonSize::Small)
                                    .variant(ButtonVariant::Primary)
                                    .disabled(self.pending)
                                    .on_click(cx.listener(|ui, _, _, cx| ui.commit_number(X, cx))),
                            ),
                    ),
            );
        }
        let mut lower = row().items_start().gap(px(14.));
        if values.dpi.is_some() {
            let temp = Section::new("临时 DPI")
                .flex_1()
                .when(values.stages.is_some(), |el| {
                    el.action(
                        Toggle::switch("temporary-dpi", "临时 DPI")
                            .checked(self.temporary_dpi)
                            .disabled(self.pending)
                            .on_change(cx.listener(|ui, &on, window, cx| {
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
                            })),
                    )
                })
                .children(split)
                .child(self.number(TempX, if self.linked { "临时灵敏度" } else { "临时 X 轴" }, "DPI"))
                .when(!self.linked, |el| el.child(self.number(TempY, "临时 Y 轴", "DPI")))
                .child(
                    row().justify_end().child(
                        Button::new("apply-temporary")
                            .label("应用临时 DPI")
                            .size(ButtonSize::Small)
                            .disabled(self.pending || !self.temporary_dpi)
                            .on_click(cx.listener(|ui, _, _, cx| ui.commit_number(TempX, cx))),
                    ),
                );
            lower = lower.child(temp);
        }
        if let Some(hz) = values.polling {
            lower = lower.child(
                Section::new("无线轮询率")
                    .flex_1()
                    .child(self.polling_choices(hz, cx).full_width(true)),
            );
        }
        page.when(values.dpi.is_some() || values.polling.is_some(), |el| el.child(lower))
    }

    pub(super) fn scroll(&self, cx: &Context<Self>) -> Div {
        let values = &self.state.values;
        let mut page = column().gap(px(14.));
        if let Some(free) = values.free_spin {
            let modes = Segmented::new("scroll-mode", free)
                .label("滚轮模式")
                .option("触觉滚动", false)
                .option("自由滚动", true)
                .full_width(true)
                .disabled(self.pending)
                .on_change(cx.listener(|ui, &on, _, cx| ui.submit(Command::Apply(Setting::FreeSpin(on)), cx)));
            page = page.child(Section::new("滚轮模式").child(modes));
        }
        let mut levels = row().items_start().gap(px(14.));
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
            let mut card = Section::new(name)
                .flex_1()
                .action(self.toggle(name, on, Command::Apply(setting), cx));
            if let Some(current) = level {
                card = card.child(
                    Segmented::new(("scroll-level", smart as usize), if on { current } else { 0 })
                        .label(if smart { "切换灵敏度" } else { "加速倍率" })
                        .options((1..=5).map(|i| (format!("档 {i}"), i)))
                        .chips(true)
                        .full_width(true)
                        .disabled(!on || self.pending)
                        .on_change(cx.listener(move |ui, &level, _, cx| {
                            let action = if smart {
                                Setting::SmartLevel(level)
                            } else {
                                Setting::AccelerationLevel(level)
                            };
                            ui.submit(Command::Apply(action), cx)
                        })),
                );
            }
            levels = levels.child(card);
        }
        page.when(values.smart.is_some() || values.acceleration.is_some(), |el| {
            el.child(levels)
        })
    }

    pub(super) fn power(&self, cx: &Context<Self>) -> Div {
        let values = &self.state.values;
        let mut full = self.state.preferences.clone();
        full.full_alert = !full.full_alert;
        let mut display = self.state.preferences.clone();
        display.display_off = !display.display_off;
        let wireless = Section::new("无线休眠与低能耗")
            .flex_1()
            .when(values.sleep_minutes.is_some(), |el| {
                el.child(self.number(Sleep, "无线休眠", "分钟"))
            })
            .when(values.low_power.is_some(), |el| {
                el.child(self.number(Low, "硬件低能耗阈值", "%"))
            })
            .child(self.number(Alert, "低电量提醒", "%"))
            .child(hint("设为 0 可关闭低电量提醒。", cx))
            .child(SettingRow::new(
                "充满提醒",
                self.toggle("充满提醒", !full.full_alert, Command::Preferences(full), cx),
            ));
        let lighting = Section::new("灯光节能")
            .flex_1()
            .child(self.number(Idle, "闲置熄灯", "分钟"))
            .child(hint("设为 0 可关闭闲置熄灯。", cx))
            .child(SettingRow::new(
                "熄屏同步熄灯",
                self.toggle("熄屏同步熄灯", !display.display_off, Command::Preferences(display), cx),
            ));
        row().items_start().gap(px(14.)).child(wireless).child(lighting)
    }
}
