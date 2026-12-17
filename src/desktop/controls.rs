use super::*;
use device_core::{Dpi, StageEdit};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    X,
    Y,
    Brightness,
    Sleep,
    Low,
    Alert,
    Idle,
    ZonePower,
}
use Field::*;

impl Field {
    pub const ALL: [Self; 8] = [X, Y, Brightness, Sleep, Low, Alert, Idle, ZonePower];
    pub fn get(self, s: &Snapshot) -> Option<u16> {
        match self {
            X | Y | ZonePower => None,
            Brightness => s.values.brightness.map(u16::from),
            Sleep => s.values.sleep_minutes,
            Low => s.values.low_power.map(u16::from),
            Alert => Some(s.preferences.low_alert as u16),
            Idle => Some(s.preferences.lights_idle as u16),
        }
    }
    fn limits(self) -> (u16, u16, u16) {
        match self {
            X | Y => (100, 35000, 1),
            Sleep => (1, 15, 1),
            Low => (5, 100, 5),
            Idle => (0, 15, 1),
            _ => (0, 100, 1),
        }
    }
}

pub(super) struct Number {
    input: Entity<InputState>,
    slider: Entity<SliderState>,
}

impl Number {
    pub fn new(field: Field, window: &mut Window, cx: &mut Context<Center>) -> Self {
        let (min, max, step) = field.limits();
        let initial = if field == ZonePower { 100 } else { min };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(initial.to_string()));
        let slider = cx.new(|_| {
            SliderState::new()
                .min(min as f32)
                .max(max as f32)
                .step(step as f32)
                .mapping(if matches!(field, X | Y) {
                    ValueMapping::Logarithmic
                } else {
                    ValueMapping::Linear
                })
                .default_value(initial as f32)
        });
        cx.subscribe_in(
            &slider,
            window,
            move |ui, _, event: &SliderEvent, window, cx| {
                let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                let value = value.start().round() as u16;
                if field == ZonePower {
                    ui.level_edited = true;
                }
                ui.fields[field as usize]
                    .input
                    .update(cx, |s, cx| s.set_value(value.to_string(), window, cx));
                if matches!(event, SliderEvent::Release(_)) && !matches!(field, X | Y | ZonePower) {
                    ui.commit_number(field, cx)
                }
                cx.notify();
            },
        )
        .detach();
        cx.subscribe_in(
            &input,
            window,
            move |ui, input, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    if field == ZonePower {
                        ui.level_edited = true;
                        cx.notify()
                    }
                    if let Ok(v) = input.read(cx).value().parse::<u16>()
                        && (min..=max).contains(&v)
                    {
                        ui.fields[field as usize]
                            .slider
                            .update(cx, |s, cx| s.set_value(v as f32, window, cx));
                    }
                }
                InputEvent::PressEnter { .. } => ui.commit_number(field, cx),
                InputEvent::Blur if !matches!(field, X | Y | ZonePower) => {
                    ui.commit_number(field, cx);
                    if ui.read(field, cx).is_err()
                        && let Some(value) = field.get(&ui.state)
                    {
                        ui.fields[field as usize].set(value, window, cx);
                    }
                }
                _ => {}
            },
        )
        .detach();
        Self { input, slider }
    }

    pub fn set(&self, value: u16, window: &mut Window, cx: &mut App) {
        self.input
            .update(cx, |i, cx| i.set_value(value.to_string(), window, cx));
        self.slider
            .update(cx, |s, cx| s.set_value(value as f32, window, cx));
    }
}

impl Center {
    pub(super) fn number(&self, field: Field, name: &'static str, suffix: &'static str) -> Div {
        let f = &self.fields[field as usize];
        row()
            .gap_3()
            .child(div().w(px(114.)).child(name))
            .child(
                div().flex_1().child(
                    Slider::new(&f.slider)
                        .accessibility_label(name)
                        .disabled(self.pending),
                ),
            )
            .child(
                div()
                    .w(px(94.))
                    .child(Input::new(&f.input).disabled(self.pending)),
            )
            .child(hint(suffix).w(px(40.)))
    }

    pub(super) fn read(&self, field: Field, cx: &App) -> Result<u16, String> {
        let (min, max, step) = field.limits();
        self.fields[field as usize]
            .input
            .read(cx)
            .value()
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|v| (min..=max).contains(v) && v % step == 0)
            .ok_or_else(|| format!("请输入 {min}～{max} 的整数，步长 {step}"))
    }

    fn commit_number(&mut self, field: Field, cx: &mut Context<Self>) {
        if field == X || field == Y {
            self.apply_dpi(cx);
            return;
        }
        let v = match self.read(field, cx) {
            Ok(value) => value,
            Err(e) => {
                self.message = Err(e);
                cx.notify();
                return;
            }
        };
        if field.get(&self.state) == Some(v) {
            return;
        }
        let mut p = self.state.preferences.clone();
        let command = match field {
            Brightness => Command::Apply(Setting::Brightness(v as u8)),
            Low => Command::Apply(Setting::LowPower(v as u8)),
            Sleep => Command::Apply(Setting::Sleep(v)),
            Alert => {
                p.low_alert = v as u8;
                Command::Preferences(p)
            }
            Idle => {
                p.lights_idle = v as u8;
                Command::Preferences(p)
            }
            _ => return,
        };
        self.submit(command, cx)
    }

    pub(super) fn load_dpi(&mut self, window: &mut Window, cx: &mut App) {
        let v = &self.state.values;
        let dpi = self
            .edit_stage
            .and_then(|i| v.stages.as_ref()?.values.get(i).copied())
            .or(v.dpi);
        if let Some(dpi) = dpi {
            self.linked = dpi.x == dpi.y;
            self.fields[X as usize].set(dpi.x, window, cx);
            self.fields[Y as usize].set(dpi.y, window, cx);
        }
    }

    fn apply_dpi(&mut self, cx: &mut Context<Self>) {
        let x = self.read(X, cx);
        let y = if self.linked {
            x.clone()
        } else {
            self.read(Y, cx)
        };
        let (Ok(x), Ok(y)) = (x, y) else {
            self.message = Err("DPI 必须是 100～35000 的整数".into());
            cx.notify();
            return;
        };
        let dpi = Dpi { x, y };
        if let Some(i) = self.edit_stage {
            self.edit_stages(StageEdit::Update(i, dpi), cx)
        } else {
            self.submit(Command::Apply(Setting::Dpi(dpi)), cx)
        }
    }

    fn edit_stages(&mut self, edit: StageEdit, cx: &mut Context<Self>) {
        if let Some(expected) = self.state.values.stages.clone() {
            self.submit(Command::EditStages { expected, edit }, cx)
        }
    }

    pub(super) fn toggle(
        &self,
        name: &'static str,
        on: bool,
        command: Command,
        cx: &mut Context<Self>,
    ) -> Switch {
        Switch::new(name)
            .accessibility_label(name)
            .checked(on)
            .disabled(self.pending)
            .on_click(cx.listener(move |ui, _, _, cx| ui.submit(command.clone(), cx)))
    }

    pub(super) fn performance(&self, cx: &mut Context<Self>) -> Div {
        let values = &self.state.values;
        let mut result = column().gap_4();
        if let Some(stages) = &values.stages {
            let mut bar = row().gap_2();
            for (i, dpi) in stages.values.iter().enumerate() {
                bar = bar.child(
                    option(("stage", i), format!("{}", dpi), i == stages.active)
                        .disabled(self.pending)
                        .on_click(cx.listener(move |ui, _, _, cx| {
                            ui.edit_stages(StageEdit::Select(i), cx)
                        })),
                );
            }
            let more = values.dpi.unwrap_or(stages.values[stages.active]);
            let paused = &self.state.preferences.disabled_stages;
            let mut resume = row().gap_2().flex_wrap().child(hint("已停用，点击恢复"));
            for (index, slot) in paused.iter().enumerate() {
                resume = resume.child(
                    Button::new(("resume", index))
                        .small()
                        .label(slot.dpi.to_string())
                        .disabled(self.pending || stages.values.len() == 5)
                        .on_click(cx.listener(move |ui, _, _, cx| {
                            ui.edit_stages(StageEdit::Enable(index), cx)
                        })),
                );
            }
            result = result.child(
                group()
                    .child(
                        row().justify_between().child(title("DPI 档位")).child(
                            row()
                                .gap_2()
                                .child(
                                    Button::new("less")
                                        .small()
                                        .icon(IconName::Minus)
                                        .label("停用当前档")
                                        .disabled(self.pending || stages.values.len() == 1)
                                        .on_click(cx.listener(move |ui, _, _, cx| {
                                            ui.edit_stage = None;
                                            ui.edit_stages(StageEdit::Disable, cx)
                                        })),
                                )
                                .child(
                                    Button::new("more")
                                        .small()
                                        .icon(IconName::Plus)
                                        .label("添加档位")
                                        .disabled(
                                            self.pending || stages.values.len() + paused.len() >= 5,
                                        )
                                        .on_click(cx.listener(move |ui, _, _, cx| {
                                            ui.edit_stages(StageEdit::Add(more), cx)
                                        })),
                                ),
                        ),
                    )
                    .child(bar.flex_wrap())
                    .when(!paused.is_empty(), |v| v.child(resume))
                    .child(hint(format!(
                        "当前为第 {} 档，点击数值切换。新增档位沿用当前 DPI。",
                        stages.active + 1
                    ))),
            );
        }
        if values.dpi.is_some() {
            let active = values.stages.as_ref().map(|s| s.active);
            let mut edit = row().gap_2().child(
                option("temp", "临时调整", self.edit_stage.is_none()).on_click(cx.listener(
                    |ui, _, win, cx| {
                        ui.edit_stage = None;
                        ui.load_dpi(win, cx);
                        cx.notify()
                    },
                )),
            );
            if let Some(i) = active {
                edit = edit.child(
                    option(
                        "edit",
                        format!("编辑第 {} 档", i + 1),
                        self.edit_stage.is_some(),
                    )
                    .on_click(cx.listener(move |ui, _, win, cx| {
                        ui.edit_stage = Some(i);
                        ui.load_dpi(win, cx);
                        cx.notify()
                    })),
                );
            }
            result = result.child(
                group()
                    .child(row().justify_between().child(title("灵敏度")).child(edit))
                    .child(self.number(X, if self.linked { "X / Y 轴" } else { "X 轴" }, "DPI"))
                    .when(!self.linked, |v| v.child(self.number(Y, "Y 轴", "DPI")))
                    .child(
                        row()
                            .justify_between()
                            .child(
                                Switch::new("link")
                                    .checked(self.linked)
                                    .label("X / Y 轴联动")
                                    .on_click(cx.listener(|ui, v: &bool, win, cx| {
                                        if !*v && let Ok(x) = ui.read(X, cx) {
                                            ui.fields[Y as usize].set(x, win, cx)
                                        }
                                        ui.linked = *v;
                                        cx.notify()
                                    })),
                            )
                            .child(
                                Button::new("apply-dpi")
                                    .primary()
                                    .disabled(self.pending)
                                    .label(match self.edit_stage {
                                        Some(i) => format!("保存第 {} 档", i + 1),
                                        None => "应用临时 DPI".into(),
                                    })
                                    .on_click(cx.listener(|ui, _, _, cx| ui.apply_dpi(cx))),
                            ),
                    ),
            );
        }
        if let Some(hz) = values.polling {
            let mut options = row().gap_2();
            for value in [125, 500, 1000] {
                options = options.child(
                    option(("hz", value as usize), format!("{value} Hz"), hz == value)
                        .disabled(self.pending)
                        .on_click(cx.listener(move |ui, _, _, cx| {
                            ui.submit(Command::Apply(Setting::Polling(value)), cx)
                        })),
                );
            }
            result =
                result.child(group().child(pair("轮询率", "鼠标向电脑报告位置的频率", options)));
        }
        result
    }

    pub(super) fn scroll(&self, cx: &mut Context<Self>) -> Div {
        let v = &self.state.values;
        let mut body = column().gap_4();
        if let Some(free) = v.free_spin {
            body = body.child(group().child(pair(
                "滚动模式",
                "可使用鼠标顶部的模式键切换",
                row().gap_2().children([false, true].map(|on| {
                    option(
                        ("free", on as usize),
                        if on { "自由滚动" } else { "触觉滚动" },
                        free == on,
                    )
                    .disabled(self.pending)
                    .on_click(cx.listener(move |ui, _, _, cx| {
                        ui.submit(Command::Apply(Setting::FreeSpin(on)), cx)
                    }))
                })),
            )));
        }
        for (id, name, desc, enabled, level) in [
            (
                0,
                "智能滚动",
                "快速拨动滚轮时自动切换至自由滚动",
                v.smart,
                v.smart_level,
            ),
            (
                1,
                "滚动加速",
                "滚动越快，一次滚过的内容越多",
                v.acceleration,
                v.acceleration_level,
            ),
        ] {
            let Some(on) = enabled else { continue };
            let toggle = if id == 0 {
                Setting::Smart(!on)
            } else {
                Setting::Acceleration(!on)
            };
            let mut panel = group().child(pair(
                name,
                desc,
                self.toggle(name, on, Command::Apply(toggle), cx),
            ));
            if let Some(current) = level {
                let mut levels = row().gap_2();
                for i in 1..=5 {
                    let action = if id == 0 {
                        Setting::SmartLevel(i)
                    } else {
                        Setting::AccelerationLevel(i)
                    };
                    levels = levels.child(
                        option((name, i as usize), i.to_string(), current == i)
                            .w(px(44.))
                            .disabled(!on || self.pending)
                            .on_click(cx.listener(move |ui, _, _, cx| {
                                ui.submit(Command::Apply(action.clone()), cx)
                            })),
                    );
                }
                panel = panel.child(rule()).child(
                    row()
                        .justify_between()
                        .child(if id == 0 {
                            "切换灵敏度"
                        } else {
                            "加速倍率"
                        })
                        .child(
                            row()
                                .gap_3()
                                .child(hint("低"))
                                .child(levels)
                                .child(hint("高")),
                        ),
                );
            }
            body = body.child(panel);
        }
        body
    }

    pub(super) fn power(&self, cx: &mut Context<Self>) -> Div {
        let v = &self.state.values;
        let mut prefs = self.state.preferences.clone();
        prefs.full_alert = !prefs.full_alert;
        let mut panel = group().child(title("无线节能"));
        if v.sleep_minutes.is_some() {
            panel = panel.child(self.number(Sleep, "闲置后休眠", "分钟"))
        }
        if v.low_power.is_some() {
            panel = panel
                .child(self.number(Low, "低能耗模式", "%"))
                .child(hint("电量降至设定值时，由鼠标进入低能耗模式。"))
        }
        column()
            .gap_4()
            .child(
                group()
                    .child(
                        row()
                            .justify_between()
                            .child(title("剩余电量"))
                            .child(title(v.battery.map_or("—".into(), |p| format!("{p}%")))),
                    )
                    .child(
                        div().h(px(9.)).rounded_full().bg(rgb(LINE)).child(
                            div()
                                .h_full()
                                .rounded_full()
                                .bg(rgb(ACCENT))
                                .w(relative(v.battery.unwrap_or(0) as f32 / 100.)),
                        ),
                    )
                    .child(hint(match v.charging {
                        Some(true) => "正在充电",
                        Some(false) => "正在使用电池",
                        None => "充电状态未知",
                    })),
            )
            .child(panel)
            .child(
                group()
                    .child(title("桌面通知"))
                    .child(self.number(Alert, "低电量提醒", "%"))
                    .child(hint("设置为 0 可关闭提醒，不影响鼠标的低能耗模式。"))
                    .child(rule())
                    .child(pair(
                        "充满通知",
                        "电池充满时提醒一次",
                        self.toggle("full", !prefs.full_alert, Command::Preferences(prefs), cx),
                    )),
            )
    }
}
