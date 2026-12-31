use device_core::keyboard::{KeyActuation, Limits};
use nyui::gpui::base::slider::{Slider as BaseSlider, SliderIndicator, SliderThumb, SliderTrack};
use nyui::motion::mix_color;

use self::Field::*;
use super::*;

#[derive(Clone, Copy)]
enum Field {
    Travel,
    Down,
    Up,
    Top,
    Bottom,
}

pub(super) fn mm(value: u16) -> String {
    if value.is_multiple_of(10) {
        format!("{:.2}", f32::from(value) / 1000.)
    } else {
        format!("{:.3}", f32::from(value) / 1000.)
    }
}

fn bounds(act: &Actuation) -> (u16, u16) {
    (
        act.travel.min_um.max(act.top_deadzone_um),
        act.travel.max_um.saturating_sub(act.bottom_deadzone_um),
    )
}

pub(super) fn sliders(window: &mut Window, cx: &mut Context<Periph>) -> [Entity<SliderState>; 5] {
    [Travel, Down, Up, Top, Bottom].map(|field| {
        let control = cx.new(|_| SliderState::new());
        cx.subscribe_in(&control, window, move |ui, _, event, window, cx| {
            if let SliderEvent::Change(value) = event
                && ui.keyboard.pending.is_none()
            {
                ui.keyboard.adjust(field, value.end() as u16);
                ui.keyboard.sync_trigger_sliders(window, cx);
                cx.notify();
            }
        })
        .detach();
        control
    })
}

impl Keyboard {
    pub(super) fn load_trigger(&mut self, window: &mut Window, cx: &mut App) {
        self.trigger = self.snapshot.data.as_ref().map(|s| s.actuation.clone());
        self.sync_trigger_sliders(window, cx);
    }

    fn current(&self, act: &Actuation) -> Option<KeyActuation> {
        self.selected.iter().find_map(|&name| act.keys.get(name).copied())
    }

    pub(super) fn sync_trigger_sliders(&self, window: &mut Window, cx: &mut App) {
        let Some(act) = &self.trigger else { return };
        let key = self.current(act).or_else(|| act.keys.values().next().copied());
        let Some(key) = key else { return };
        let deadzone = Limits {
            min_um:  0,
            max_um:  1000,
            step_um: act.rt.step_um,
        };
        for (field, value, limits) in [
            (
                Travel,
                key.travel_um,
                Limits {
                    min_um: 0,
                    ..act.travel
                },
            ),
            (Down, key.down_um, act.rt),
            (Up, key.up_um, act.rt),
            (Top, act.top_deadzone_um, deadzone),
            (Bottom, act.bottom_deadzone_um, deadzone),
        ] {
            self.sliders[field as usize].update(cx, |slider, cx| {
                slider.set_max(f32::from(limits.max_um), window, cx);
                slider.set_min(f32::from(limits.min_um), window, cx);
                slider.set_step(f32::from(limits.step_um), window, cx);
                slider.set_value(f32::from(value), window, cx);
            });
        }
    }

    fn adjust(&mut self, field: Field, value: u16) {
        let Some(act) = &mut self.trigger else { return };
        match field {
            Top => act.top_deadzone_um = value,
            Bottom => act.bottom_deadzone_um = value,
            _ => {},
        }
        let (lo, hi) = bounds(act);
        if lo > hi {
            return;
        }
        for &name in &self.selected {
            if let Some(key) = act.keys.get_mut(name) {
                match field {
                    Travel => key.travel_um = value.clamp(lo, hi),
                    Down => key.down_um = value,
                    Up => key.up_um = value,
                    Top | Bottom => key.travel_um = key.travel_um.clamp(lo, hi),
                }
            }
        }
    }

    fn track(&self, act: &Actuation, disabled: bool, window: &mut Window, cx: &mut App) -> BaseSlider {
        let theme = ThemeManager::current(cx);
        let control = &self.sliders[Travel as usize];
        let focus = window
            .use_keyed_state("atk-trigger-focus", cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let max = f32::from(act.travel.max_um.max(1));
        let pos = control.read(cx).percentage().end;
        let top = f32::from(act.top_deadzone_um) / max;
        let bottom = f32::from(act.bottom_deadzone_um) / max;
        let strength = if disabled { theme.elevation.disabled_opacity } else { 1. };
        let tone = |color| mix_color(theme.colors.surface, color, strength);
        let red = tone(rgb(0xEF4444).into()).opacity(0.82);
        let green = tone(theme.colors.success);
        BaseSlider::new(control)
            .accessibility_label("触发行程")
            .disabled(disabled)
            .when(!disabled, |el| el.track_focus(&focus).cursor_pointer())
            .w_full()
            .px(px(8.))
            .child(
                SliderTrack::new(control)
                    .disabled(disabled)
                    .flex()
                    .items_center()
                    .w_full()
                    .h(px(28.))
                    .child(
                        SliderIndicator::new(control)
                            .relative()
                            .w_full()
                            .h(px(12.))
                            .rounded_full()
                            .bg(tone(rgb(0x222226).into()))
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .h_full()
                                    .rounded_l_full()
                                    .w(relative(top))
                                    .bg(red),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .right_0()
                                    .h_full()
                                    .rounded_r_full()
                                    .w(relative(bottom))
                                    .bg(red),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(relative(top))
                                    .h_full()
                                    .w(relative((pos - top).max(0.)))
                                    .bg(green.opacity(0.25)),
                            )
                            .child(
                                SliderThumb::new(control)
                                    .disabled(disabled)
                                    .absolute()
                                    .left(relative(pos))
                                    .ml(px(-8.))
                                    .top(px(-2.))
                                    .size(px(16.))
                                    .rounded_full()
                                    .bg(green)
                                    .border_2()
                                    .border_color(tone(white()))
                                    .when(!disabled && focus.is_focused(window), |el| {
                                        el.shadow(theme.metrics.focus_ring(theme.colors.focus))
                                    }),
                            ),
                    ),
            )
    }
}

impl Periph {
    pub(super) fn trigger_page(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let keyboard = &self.keyboard;
        let Some(act) = &keyboard.trigger else { return column() };
        let current = keyboard.current(act);
        let busy = keyboard.pending.is_some();
        let disabled = busy || current.is_none();
        let dirty = keyboard.snapshot.data.as_ref().is_some_and(|s| s.actuation != *act);
        let theme = ThemeManager::current(cx);
        let rt = current.is_some_and(|k| k.rt);
        let mixed = keyboard
            .selected
            .iter()
            .any(|&name| act.keys.get(name).copied() != current);
        let (lo, hi) = bounds(act);
        let conflicts = act.keys.values().filter(|k| !(lo..=hi).contains(&k.travel_um)).count();
        let tools = [
            ("atk-all", "全选"),
            ("atk-invert", "反选"),
            ("atk-wasd", "选择 WASD"),
            ("atk-none", "取消选中"),
        ]
        .map(|(id, label)| {
            action_button(id, label)
                .disabled(busy)
                .on_click(cx.listener(move |ui, _, window, cx| {
                    let keyboard = &mut ui.keyboard;
                    keyboard.selected = KEYS
                        .iter()
                        .map(|key| key.name)
                        .filter(|name| match id {
                            "atk-all" => true,
                            "atk-invert" => !keyboard.selected.contains(name),
                            "atk-wasd" => matches!(*name, "W" | "A" | "S" | "D"),
                            _ => false,
                        })
                        .collect();
                    keyboard.sync_trigger_sliders(window, cx);
                    cx.notify();
                }))
        });
        let reset = action_button("atk-reset-trigger", "恢复默认")
            .disabled(busy)
            .on_click(cx.listener(|ui, _, window, cx| {
                ui.confirm_keyboard(
                    "恢复全部触发设置",
                    "所有按键的触发行程、快速触发和全局死区都将恢复默认值。",
                    KeyboardCommand::ResetActuation,
                    window,
                    cx,
                )
            }));
        let board = card()
            .bg(rgb(0x111111))
            .p(px(16.))
            .child(
                row()
                    .flex_wrap()
                    .justify_end()
                    .px(px(2.))
                    .gap(px(6.))
                    .children(tools)
                    .child(reset),
            )
            .child(self.key_grid(cx));
        let track = keyboard.track(act, disabled, window, cx);
        let detail = |text| hint(text, cx).font_family(theme.typography.mono_family.clone());
        let note = if conflicts > 0 {
            hint(
                format!("{conflicts} 键触发点落入死区，请选中后调整行程或缩小死区。"),
                cx,
            )
            .text_color(theme.colors.danger)
        } else if current.is_none() {
            hint("选择键帽后可调整行程和快速触发。", cx)
        } else if mixed {
            hint("所选按键的设置不同。此处显示首键，调整将应用到所有选中键。", cx)
        } else {
            hint("拖动绿色手柄调整触发点。行程越短，越容易误触。", cx)
        };
        let trigger =
            section("触发行程")
                .action(detail(format!("{} ～ {} mm", mm(lo), mm(hi))))
                .child(
                    column()
                        .debug_selector(|| "atk-track".into())
                        .gap(px(4.))
                        .child(track)
                        .child(
                            row()
                                .justify_between()
                                .child(
                                    detail(format!("顶死区 {} mm", mm(act.top_deadzone_um)))
                                        .text_color(theme.colors.danger),
                                )
                                .child(
                                    detail(current.map_or_else(
                                        || "未选中".into(),
                                        |k| format!("当前触发点 {} mm", mm(k.travel_um)),
                                    ))
                                    .text_color(theme.colors.success),
                                )
                                .child(
                                    detail(format!("底死区 {} mm", mm(act.bottom_deadzone_um)))
                                        .text_color(theme.colors.danger),
                                ),
                        ),
                )
                .child(
                    row()
                        .gap(px(8.))
                        .child(note.flex_1())
                        .child(
                            action_button("atk-trigger-cancel", "取消")
                                .disabled(busy || !dirty)
                                .on_click(cx.listener(|ui, _, window, cx| {
                                    ui.keyboard.load_trigger(window, cx);
                                    cx.notify();
                                })),
                        )
                        .child(
                            primary_button("atk-trigger-save", "保存")
                                .disabled(busy || !dirty || conflicts > 0)
                                .on_click(cx.listener(|ui, _, _, cx| {
                                    if let Some(act) = ui.keyboard.trigger.clone() {
                                        ui.submit_keyboard(KeyboardCommand::SetActuation(act), cx);
                                    }
                                })),
                        ),
                );
        let toggle = switch(
            "atk-rt",
            "快速触发",
            rt,
            disabled,
            cx.listener(|ui, &on, _, cx| {
                if let Some(act) = &mut ui.keyboard.trigger {
                    for &name in &ui.keyboard.selected {
                        if let Some(key) = act.keys.get_mut(name) {
                            key.rt = on;
                        }
                    }
                }
                cx.notify();
            }),
        );
        let slider = |field: Field, label, disabled| {
            let control = &keyboard.sliders[field as usize];
            slider_row(
                label,
                detail(format!("{} mm", mm(control.read(cx).value().end() as u16))),
                Slider::new(control, label).disabled(disabled),
                cx,
            )
        };
        let rapid = section("快速触发 (RT)")
            .flex_1()
            .action(toggle)
            .child(slider(Down, "按下（触发）", disabled || !rt))
            .child(slider(Up, "抬起（重置）", disabled || !rt))
            .child(hint("根据按下和抬起的距离动态触发与重置按键。", cx));
        let zones = section("死区设置")
            .flex_1()
            .child(slider(Top, "顶部死区（按下）", busy))
            .child(slider(Bottom, "底部死区（抬起）", busy))
            .child(hint("死区对全键生效。顶部减少误触，底部减少回弹断触。", cx));
        column()
            .gap(px(14.))
            .child(board)
            .child(trigger)
            .child(row().gap(px(14.)).items_stretch().child(rapid).child(zones))
    }
}
