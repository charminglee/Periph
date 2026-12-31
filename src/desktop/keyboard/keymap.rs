use device_core::keyboard::Binding;
use device_core::macros::{Shortcut, key_code};
use vendor_atk::keymap::parse_action;

use super::*;
use crate::desktop::buttons::binding_group;

type ActionGroup = (&'static str, &'static [(&'static str, &'static str)]);

const GROUPS: [ActionGroup; 6] = [
    (
        "鼠标动作",
        &[
            ("LeftClick", "左键"),
            ("RightClick", "右键"),
            ("MiddleClick", "中键"),
            ("MouseBack", "后退"),
            ("MouseForward", "前进"),
            ("WheelUp", "滚轮向上"),
            ("WheelDown", "滚轮向下"),
        ],
    ),
    (
        "背光控制",
        &[
            ("ToggleRGB", "背光开关"),
            ("BrightnessUp", "亮度加"),
            ("BrightnessDown", "亮度减"),
            ("NextEffect", "切换灯效"),
            ("SpeedUp", "速度加"),
            ("SpeedDown", "速度减"),
        ],
    ),
    (
        "配置文件",
        &[
            ("Profile1", "板载配置 1"),
            ("Profile2", "板载配置 2"),
            ("Profile3", "板载配置 3"),
            ("Profile4", "板载配置 4"),
        ],
    ),
    (
        "键盘与媒体",
        &[
            ("Ctrl+C", "Ctrl+C"),
            ("Ctrl+V", "Ctrl+V"),
            ("Win", "Win"),
            ("Alt+Tab", "Alt+Tab"),
            ("PlayPause", "播放 / 暂停"),
            ("VolumeUp", "音量加"),
            ("VolumeDown", "音量减"),
            ("Mute", "静音"),
            ("PreviousTrack", "上一曲"),
            ("NextTrack", "下一曲"),
        ],
    ),
    (
        "系统与功能",
        &[
            ("Win+E", "资源管理器"),
            ("Calculator", "计算器"),
            ("Win+L", "锁屏"),
            ("Win+Tab", "任务视图"),
            ("Fn", "Fn"),
            ("WinLock", "Win 键锁定"),
        ],
    ),
    (
        "绑定宏 / 其他",
        &[
            ("M1", "M1"),
            ("M2", "M2"),
            ("M3", "M3"),
            ("M4", "M4"),
            ("M5", "M5"),
            ("M6", "M6"),
            ("M7", "M7"),
            ("M8", "M8"),
            ("Disabled", "禁用"),
        ],
    ),
];

fn binding_label(key: &str, binding: &Binding) -> String {
    let native = match key {
        "CAPS" => "CapsLock",
        "BKSP" => "Backspace",
        "DEL" => "Delete",
        "INS" => "Insert",
        "PGUP" => "PageUp",
        "PGDN" => "PageDown",
        "LCTRL" => "Ctrl",
        "LALT" => "Alt",
        "LSHIFT" => "Shift",
        "LWIN" => "Win",
        _ => key,
    };
    if key_code(native).map(|code| [0, code]) == Some(binding.raw) || (key == "FN" && binding.raw == [0x52, 0x21]) {
        return String::new();
    }
    let Some(action) = binding.action.as_deref() else {
        let [hi, lo] = binding.raw;
        return format!("未知 0x{hi:02X}{lo:02X}");
    };
    if action == "Transparent" {
        return "透传".into();
    }
    GROUPS
        .iter()
        .flat_map(|(_, items)| items.iter())
        .find(|(name, _)| *name == action)
        .map_or(action, |(_, label)| *label)
        .to_owned()
}

fn legend(name: &'static str) -> &'static str {
    match name {
        "LEFT" => "←",
        "UP" => "↑",
        "RIGHT" => "→",
        "DOWN" => "↓",
        "LCTRL" | "RCTRL" => "Ctrl",
        "LALT" | "RALT" => "Alt",
        "LWIN" => "Win",
        "LSHIFT" | "RSHIFT" => "Shift",
        "PGUP" => "PgUp",
        "PGDN" => "PgDn",
        "BKSP" => "Backspace",
        "ENTER" => "Enter",
        "CAPS" => "Caps",
        "SPACE" => "Space",
        _ => name,
    }
}

impl Periph {
    pub(super) fn key_grid(&self, cx: &Context<Self>) -> Div {
        let keyboard = &self.keyboard;
        let Some(state) = &keyboard.snapshot.data else {
            return column();
        };
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let pending = keyboard.pending.is_some();
        let bindings = match keyboard.layer {
            Layer::Base => &state.base,
            Layer::Fn => &state.function,
        };
        let keys = (0..5).map(|index| {
            let keys = KEYS.iter().filter(|key| key.row == index).map(|key| {
                let name = key.name;
                let label = legend(name);
                let mut leds = Vec::new();
                let (selected, detail, rt) = match keyboard.page {
                    2 => {
                        let key = keyboard.trigger.as_ref().and_then(|act| act.keys.get(name));
                        (
                            keyboard.selected.contains(name),
                            key.map_or_else(String::new, |k| actuation::mm(k.travel_um)),
                            key.is_some_and(|k| k.rt),
                        )
                    },
                    3 => {
                        let detail = bindings
                            .get(name)
                            .map(|binding| binding_label(name, binding))
                            .unwrap_or_default();
                        (keyboard.key == name, detail, false)
                    },
                    _ => {
                        if let Some(color) = keyboard.paint.get(name) {
                            leds.push(*color);
                        } else if let Some(colors) = state.lighting.custom.get(name) {
                            leds.extend_from_slice(colors);
                        }
                        (keyboard.paint.contains_key(name), String::new(), false)
                    },
                };
                let color = leds
                    .first()
                    .map(|&[r, g, b]| Hsla::from(rgb(u32::from_be_bytes([0, r, g, b]))));
                let accent = color.unwrap_or(c.accent);
                let background = if selected && color.is_none() {
                    c.accent
                } else {
                    color.map_or(rgb(0x202024).into(), |color| color.opacity(0.32))
                };
                let fg = if selected && color.is_none() {
                    c.on_accent
                } else {
                    c.text
                };
                let line = if selected {
                    c.accent
                } else if color.is_some() {
                    accent
                } else {
                    c.border
                };
                let face = gpui::base::Button::new(format!("atk-key-{name}"))
                    .debug_selector(|| format!("atk-key-{name}"))
                    .accessibility_label(format!("{name} {detail}{}", if rt { "，已开启快速触发" } else { "" }))
                    .aria_toggled(selected.into())
                    .disabled(pending)
                    .relative()
                    .w_full()
                    .h(px(45.))
                    .min_w_0()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(line)
                    .bg(background)
                    .text_color(fg)
                    .text_size(px(11.))
                    .line_height(px(15.))
                    .font_weight(FontWeight::MEDIUM)
                    .when(!pending, |el| {
                        el.cursor_pointer()
                            .hover(|s| s.border_color(white()))
                            .focus_visible(|s| s.shadow(theme.metrics.focus_ring(c.focus)))
                    })
                    .child(div().max_w_full().truncate().child(label))
                    .when(!detail.is_empty(), |el| {
                        el.child(
                            div()
                                .max_w_full()
                                .truncate()
                                .font_family(theme.typography.mono_family.clone())
                                .text_size(px(10.))
                                .text_color(
                                    if selected {
                                        fg.opacity(0.8)
                                    } else if keyboard.page == 3 {
                                        c.success
                                    } else {
                                        c.text_muted
                                    },
                                )
                                .child(detail),
                        )
                    })
                    .when(rt, |el| {
                        el.child(
                            div()
                                .absolute()
                                .top(px(3.))
                                .right(px(3.))
                                .size(px(5.))
                                .rounded_full()
                                .bg(c.success),
                        )
                    })
                    .when(!leds.is_empty(), |el| {
                        el.child(
                            row()
                                .w(relative(0.75))
                                .mt(px(3.))
                                .gap(px(2.))
                                .children(leds.into_iter().map(|[r, g, b]| {
                                    div()
                                        .flex_1()
                                        .h(px(4.))
                                        .rounded_full()
                                        .bg(rgb(u32::from_be_bytes([0, r, g, b])))
                                })),
                        )
                    })
                    .on_click(cx.listener(move |ui, _, window, cx| {
                        let keyboard = &mut ui.keyboard;
                        match keyboard.page {
                            2 => {
                                if !keyboard.selected.remove(name) {
                                    keyboard.selected.insert(name);
                                }
                                keyboard.sync_trigger_sliders(window, cx);
                            },
                            3 => {
                                keyboard.key = name;
                                ui.shortcut = None;
                            },
                            4 => {
                                if let Some(hex) = lights::color(&keyboard.color, cx) {
                                    let [_, r, g, b] = hex.to_be_bytes();
                                    keyboard.paint.insert(name.into(), [r, g, b]);
                                }
                            },
                            _ => return,
                        }
                        cx.notify();
                    }));
                div()
                    .w(relative(f32::from(key.width_quarters) / 64.))
                    .flex_shrink_0()
                    .min_w_0()
                    .px(px(2.))
                    .child(face)
            });
            row().w_full().children(keys)
        });
        column().w_full().gap(px(4.)).children(keys)
    }

    fn assign_keyboard(&mut self, raw: [u8; 2], cx: &mut Context<Self>) {
        self.submit_keyboard(
            KeyboardCommand::SetKeyBinding {
                layer: self.keyboard.layer,
                key: self.keyboard.key.into(),
                raw,
            },
            cx,
        );
    }

    pub(super) fn keyboard_mapping(&self, state: &KeyboardState, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let keyboard = &self.keyboard;
        let disabled = keyboard.pending.is_some();
        let layer = keyboard.layer;
        let key = keyboard.key;
        let binding = match layer {
            Layer::Base => &state.base,
            Layer::Fn => &state.function,
        }
        .get(key);
        let tabs = Segmented::new("atk-layer", layer)
            .label("Windows 键位层")
            .options([("基础层", Layer::Base), ("Fn 层", Layer::Fn)])
            .disabled(disabled)
            .on_change(cx.listener(|ui, &layer, _, cx| {
                ui.keyboard.layer = layer;
                ui.shortcut = None;
                cx.notify();
            }));
        let reset = action_button("atk-reset-layer", "重置当前层")
            .disabled(disabled)
            .on_click(cx.listener(move |ui, _, window, cx| {
                ui.confirm_keyboard(
                    "重置当前层",
                    "将当前层全部按键恢复为出厂映射，另一层保持不变。",
                    KeyboardCommand::ResetKeymapLayer(layer),
                    window,
                    cx,
                )
            }));
        let board = card()
            .bg(rgb(0x111111))
            .p(px(16.))
            .child(row().justify_between().child(tabs).child(reset))
            .child(self.key_grid(cx));
        let reset_key = action_button("atk-reset-key", "恢复默认")
            .disabled(disabled)
            .on_click(cx.listener(move |ui, _, _, cx| {
                ui.submit_keyboard(KeyboardCommand::ResetKeyBinding { layer, key: key.into() }, cx)
            }));
        let mut actions = section(key).gap(px(13.)).action(reset_key);
        for (group, items) in GROUPS {
            let mut choices = Vec::new();
            for &(action, label) in items {
                let combo = if action.contains('+') {
                    Shortcut::parse(action).ok()
                } else {
                    None
                };
                let raw = parse_action(action).ok();
                let active = raw.is_some() && binding.map(|b| b.raw) == raw;
                let empty = match raw {
                    Some([0x77, index]) => state.macros.get(usize::from(index)).is_none_or(|m| m.steps.is_empty()),
                    _ => false,
                };
                let label = if empty { format!("{label} · 空") } else { label.into() };
                choices.push(
                    chip(
                        format!("atk-bind-{action}"),
                        label,
                        active,
                        disabled || empty || (raw.is_none() && combo.is_none()),
                        cx,
                    )
                    .on_click(cx.listener(move |ui, _, _, cx| {
                        if let Some(combo) = combo {
                            ui.shortcut = Some(combo);
                            cx.notify();
                        } else if let Some(raw) = raw
                            && !active
                        {
                            ui.assign_keyboard(raw, cx);
                        }
                    })),
                );
            }
            actions = actions.child(
                binding_group(group, cx).child(
                    choice_group(format!("atk-group-{group}"), group, choices, window, cx)
                        .flex_wrap()
                        .gap(px(7.)),
                ),
            );
        }
        let shortcut = self.shortcut.map(|key| key.to_string());
        let combo = shortcut.as_ref().is_some_and(|s| s.contains('+'));
        let raw = shortcut.as_deref().and_then(|text| parse_action(text).ok());
        let empty = state
            .macros
            .iter()
            .find(|m| m.steps.is_empty() && macros::references(state, m.slot).next().is_none())
            .map(|m| m.slot);
        let usable = empty.is_some() && keyboard.editing_macro.is_none();
        let label = match (combo, empty) {
            (true, Some(slot)) => format!("用空闲 M{slot} 保存组合键"),
            (true, None) => "没有可用空槽".into(),
            _ => "绑定按键或组合键".into(),
        };
        let assign = action_button("atk-set-key", label)
            .disabled(disabled || self.binding_focus.is_focused(window) || if combo { !usable } else { raw.is_none() })
            .on_click(cx.listener(move |ui, _, window, cx| {
                if combo && let (Some(slot), Some(text)) = (empty, &shortcut) {
                    ui.open_keyboard_macro(slot, Some(text), window, cx);
                } else if let Some(raw) = raw {
                    ui.assign_keyboard(raw, cx);
                }
            }));
        actions = actions.child(
            binding_group("键盘", cx)
                .child(
                    row()
                        .gap(px(10.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(self.shortcut_recorder(disabled, window, cx)),
                        )
                        .child(assign),
                )
                .when(combo, |el| {
                    el.child(hint(
                        if keyboard.editing_macro.is_some() {
                            "请先完成当前宏编辑，再创建组合键。"
                        } else {
                            "组合键使用板载宏。保存后请返回此页，点击对应的宏槽进行绑定。"
                        },
                        cx,
                    ))
                }),
        );
        column().gap(px(14.)).child(board).child(actions)
    }
}
