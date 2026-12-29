use device_core::Dpi;
use device_core::buttons::{Action, Button as Key};
use device_core::macros::{Playback, Shortcut};
use device_core::profiles::Edit;

use super::*;

// 860 × 392 的标注图中，依次为标签高度、折点横坐标和 330 × 330 正俯视图上的按键坐标。
const CALLOUTS: [(Key, f32, f32, f32, f32); 13] = [
    (Key::Left, 46., 326., 406., 98.),
    (Key::Middle, 98., 318., 430., 128.),
    (Key::TiltLeft, 150., 312., 416., 138.),
    (Key::Clutch, 202., 308., 371., 169.),
    (Key::Forward, 254., 310., 372., 198.),
    (Key::Back, 304., 314., 378., 226.),
    (Key::Profile, 352., 326., 392., 292.),
    (Key::Right, 58., 534., 454., 98.),
    (Key::WheelUp, 114., 542., 430., 112.),
    (Key::TiltRight, 170., 546., 444., 138.),
    (Key::WheelDown, 226., 546., 430., 152.),
    (Key::ScrollMode, 282., 542., 430., 174.),
    (Key::Dpi, 338., 534., 430., 196.),
];

impl Center {
    fn assign(&mut self, action: Action, cx: &mut Context<Self>) {
        let board = &self.state.board;
        let button = self.edit_button;
        if let (Some(slot), Some(&expected)) = (board.active, board.bindings.get(&button)) {
            self.edit(
                Edit::Assign {
                    profile: self.state.current_profile,
                    slot,
                    button,
                    expected,
                    action,
                },
                cx,
            );
        }
    }

    fn button_map(&self, cx: &mut Context<Self>) -> Card {
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let m = &theme.metrics;
        let ty = &theme.typography;
        let board = &self.state.board;
        let mut labels = Vec::with_capacity(CALLOUTS.len());
        let mut lines = Vec::with_capacity(CALLOUTS.len());
        for (i, (key, y, bend, x, target_y)) in CALLOUTS.into_iter().enumerate() {
            let left = bend < 430.;
            let active = key == self.edit_button;
            let action = board.bindings.get(&key).copied();
            let locked = key == Key::Left || matches!(action, None | Some(Action::Unknown));
            let custom = !locked && action != Some(key.standard());
            let label = match action {
                Some(action) if key != Key::Left => self
                    .state
                    .library
                    .linked_macro(board, action)
                    .map(|item| format!("宏 · {}", item.name))
                    .unwrap_or_else(|| action.to_string()),
                _ => key.label().to_owned(),
            };
            let (text, stroke, marker, dot) = if active {
                (white(), white(), white(), c.on_accent)
            } else if custom {
                (c.success, c.success.opacity(0.55), c.success, rgb(0x0A1F16).into())
            } else {
                (
                    rgb(0xD4D4D8).into(),
                    white().opacity(0.20),
                    c.on_inverse_muted,
                    rgb(0x52525B).into(),
                )
            };
            lines.push((left, y, bend, x, target_y, stroke, marker, active));
            let button = gpui::base::Button::new(("key", i))
                .debug_selector(|| format!("key-{i}"))
                .accessibility_label(format!("{}，{label}", key.label()))
                .aria_toggled(active.into())
                .disabled(locked || self.pending)
                .max_w_full()
                .h(px(32.))
                .px(px(10.))
                .gap(px(12.))
                .rounded_full()
                .border(m.border)
                .border_color(white().opacity(if active { 0.24 } else { 0. }))
                .bg(white().opacity(if active { 0.08 } else { 0. }))
                .text_size(px(13.))
                .line_height(px(19.5))
                .font_weight(if active { ty.semibold } else { FontWeight::NORMAL })
                .text_color(text)
                .when(!left, |el| el.flex_row_reverse())
                .when(locked, |el| el.opacity(0.42))
                .when(!locked && !self.pending, |el| {
                    el.cursor_pointer()
                        .focus_visible(|s| s.shadow(m.focus_ring(c.focus)))
                        .when(!active, |el| el.hover(|s| s.bg(white().opacity(0.05))))
                })
                .child(div().min_w_0().max_w(px(168.)).truncate().child(label))
                .child(
                    div()
                        .flex_shrink_0()
                        .size(px(8.))
                        .rounded_full()
                        .bg(dot)
                        .when(active || custom, |el| {
                            let ring = px(if active { 4.4 } else { 4. });
                            el.size(ring * 4.).mx(-ring).border(ring).border_color(marker)
                        }),
                )
                .on_click(cx.listener(move |ui, _, _, cx| {
                    ui.edit_button = key;
                    cx.notify();
                }));
            labels.push(
                row()
                    .absolute()
                    .top(px(y - 16.))
                    .w(relative(210. / 860.))
                    .when(left, |el| el.left(px(14.)).justify_end())
                    .when(!left, |el| el.right(px(14.)))
                    .child(button),
            );
        }
        let guides = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let scale = bounds.size.width / 860.;
                for (left, y, bend, x, target_y, stroke, dot, active) in lines {
                    let start = bounds.left() + scale * if left { 218. } else { 642. };
                    let y = bounds.top() + px(y);
                    let end = point(bounds.left() + scale * x, bounds.top() + px(target_y));
                    let mut path = PathBuilder::stroke(px(if active { 1.6 } else { 1.1 }));
                    path.move_to(point(start, y));
                    path.line_to(point(bounds.left() + scale * bend, y));
                    path.line_to(end);
                    if let Ok(path) = path.build() {
                        window.paint_path(path, stroke);
                    }
                    let diameter = px(if active { 7. } else { 4.4 });
                    let marker = Bounds::centered_at(end, size(diameter, diameter));
                    window.paint_quad(fill(marker, dot).corner_radii(diameter * 0.5));
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full();

        Card::new()
            .py(px(12.))
            .px(px(16.))
            .items_center()
            .bg(rgb(0x111111))
            .child(
                row()
                    .relative()
                    .justify_center()
                    .w_full()
                    .max_w(px(860.))
                    .h(px(392.))
                    .child(
                        div()
                            .size(px(330.))
                            .overflow_hidden()
                            .child(img(self.mouse.clone()).size_full().object_fit(ObjectFit::Cover)),
                    )
                    .child(guides)
                    .children(labels),
            )
    }

    fn key_actions(&self, current: Action, disabled: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = ThemeManager::current(cx);
        let library = &self.state.library;
        let selected = library
            .linked_macro(&self.state.board, current)
            .map_or(current, |item| Action::Macro(item.id));
        let labels = |items: &[Action]| {
            items
                .iter()
                .map(|&action| {
                    let label = match action {
                        Action::Mouse(Key::TiltLeft | Key::TiltRight) => format!("{action}（单次）"),
                        _ => action.to_string(),
                    };
                    (action, label)
                })
                .collect::<Vec<_>>()
        };
        let mut keyboard = ["Ctrl+C", "Ctrl+V", "Win", "Alt+Tab"]
            .into_iter()
            .filter_map(|name| {
                Shortcut::parse(name)
                    .ok()
                    .map(|key| (Action::Keyboard(key), name.to_owned()))
            })
            .collect::<Vec<_>>();
        keyboard.extend(labels(&[
            Action::PlayPause,
            Action::VolumeUp,
            Action::VolumeDown,
            Action::Mute,
            Action::Previous,
            Action::Next,
        ]));
        let mut macros = library
            .macros
            .iter()
            .map(|item| {
                let label = match item.playback {
                    Playback::Once => format!("宏 · {}", item.name),
                    mode => format!("宏 · {} · {mode}", item.name),
                };
                (Action::Macro(item.id), label)
            })
            .collect::<Vec<_>>();
        macros.push((Action::Disabled, Action::Disabled.to_string()));
        let groups = [
            (
                "鼠标动作",
                labels(&[
                    Action::Mouse(Key::Left),
                    Action::Mouse(Key::Right),
                    Action::Mouse(Key::Middle),
                    Action::Mouse(Key::Back),
                    Action::Mouse(Key::Forward),
                    Action::DoubleClick,
                    Action::Mouse(Key::WheelUp),
                    Action::Mouse(Key::WheelDown),
                    Action::Mouse(Key::TiltLeft),
                    Action::Mouse(Key::TiltRight),
                ]),
            ),
            (
                "DPI 与滚轮",
                labels(&[
                    Action::CycleDpi,
                    Action::CycleDpiBack,
                    Action::DpiUp,
                    Action::DpiDown,
                    Key::Clutch.standard(),
                    Action::ScrollMode,
                ]),
            ),
            ("配置文件", labels(&[Action::CycleLocalBack, Action::CycleProfile])),
            ("键盘与媒体", keyboard),
            ("绑定宏 / 其他", macros),
        ];
        let mut body = column().gap(px(13.));
        let available = |a| a != Action::CycleLocalBack || self.edit_button == Key::ScrollMode;
        for (name, items) in groups {
            let tab_stop = items
                .iter()
                .position(|&(action, _)| selected == action && available(action))
                .or_else(|| items.iter().position(|&(action, _)| available(action)));
            let mut choices = Vec::with_capacity(items.len());
            for (i, (action, label)) in items.into_iter().enumerate() {
                let id = match action {
                    Action::Macro(id) => format!("bind-macro-{id}"),
                    _ => format!("assign-{name}-segment-{i}"),
                };
                choices.push(
                    chip(id, label, selected == action, disabled || !available(action), cx)
                        .tab_stop(tab_stop == Some(i))
                        .on_click(cx.listener(move |ui, _, _, cx| {
                            if action != current {
                                ui.assign(action, cx);
                            }
                        })),
                );
            }
            body = body.child(
                column()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(11.))
                            .line_height(px(16.5))
                            .text_color(theme.colors.on_inverse_muted)
                            .child(name),
                    )
                    .child(
                        choice_group(format!("assign-{name}"), name, choices, window, cx)
                            .flex_wrap()
                            .gap(px(7.)),
                    ),
            );
        }
        body
    }

    pub(super) fn buttons(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let board = &self.state.board;
        let button = self.edit_button;
        let theme = ThemeManager::current(cx);
        let m = &theme.metrics;
        let page = column().gap(px(14.)).child(self.button_map(cx));
        let Some(&current) = board.bindings.get(&button).filter(|&&a| a != Action::Unknown) else {
            return page.child(
                card().child(
                    EmptyState::new("暂无可用映射")
                        .description(board.error.clone().unwrap_or_else(|| "请选择可修改的按键。".into())),
                ),
            );
        };
        let disabled = self.pending || board.active.is_none();
        let note = board.error.clone().unwrap_or_else(|| {
            let slot = board.active.map_or("—".into(), |s| s.to_string());
            match self
                .state
                .current_profile
                .and_then(|id| self.state.library.profile(id).ok())
            {
                Some(p) => format!("板载配置 {slot} · 左键保留主点击。改键会同步到本地配置「{}」。", p.name),
                None => format!("板载配置 {slot} · 左键保留主点击。改键只写入当前槽。"),
            }
        });
        let actions = section(button.label())
            .gap(px(14.))
            .action(
                action_button("restore-key", "恢复默认")
                    .size(ButtonSize::Small)
                    .disabled(disabled)
                    .on_click(cx.listener(move |ui, _, _, cx| ui.assign(button.standard(), cx))),
            )
            .child(self.key_actions(current, disabled, window, cx).mb(px(12.)));
        page.child(actions).child(
            card()
                .gap(px(12.))
                .child(hint(note, cx))
                .child(hint(
                    if self.state.library.macros.is_empty() {
                        "先在「宏」页新建或录制宏。".into()
                    } else {
                        format!(
                            "点击宏写入鼠标。{}",
                            board
                                .macro_space
                                .map(|n| format!("板载剩余 {n} 字节"))
                                .unwrap_or_default()
                        )
                    },
                    cx,
                ))
                .when(button == Key::ScrollMode, |g| {
                    g.child(hint(
                        "启用反向循环后，松开按键切到上一份本地配置，需要托盘后台运行。",
                        cx,
                    ))
                })
                .child(Divider::new())
                .child(
                    row()
                        .gap(m.spacing.md)
                        .child("键盘")
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(TextInput::new(&self.keyboard).surface(Surface::Inverse)),
                        )
                        .child(
                            action_button("set-key", "绑定按键或组合键")
                                .disabled(disabled)
                                .on_click(cx.listener(|ui, _, _, cx| {
                                    match Shortcut::parse(&ui.keyboard.read(cx).value()) {
                                        Ok(k) => ui.assign(Action::Keyboard(k), cx),
                                        Err(e) => {
                                            ui.message = Err(e.to_string());
                                            cx.notify()
                                        },
                                    }
                                })),
                        ),
                )
                .child(
                    row()
                        .gap(m.spacing.md)
                        .child("DPI")
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(TextInput::new(&self.clutch_dpi).surface(Surface::Inverse)),
                        )
                        .child(
                            action_button("set-clutch", "按住切换 DPI")
                                .disabled(disabled)
                                .on_click(cx.listener(|ui, _, _, cx| {
                                    if let Ok(v) = ui.clutch_dpi.read(cx).value().trim().parse() {
                                        ui.assign(Action::Clutch(Dpi { x: v, y: v }), cx)
                                    } else {
                                        ui.message = Err("请填写 100～35000 之间的 DPI".into());
                                        cx.notify()
                                    }
                                })),
                        ),
                ),
        )
    }
}
