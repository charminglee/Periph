use device_core::Dpi;
use device_core::buttons::{Action, Button as Key};
use device_core::macros::Shortcut;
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

const ACTIONS: &[(&str, &[Action])] = &[
    (
        "鼠标功能",
        &[
            Action::Mouse(Key::Left),
            Action::Mouse(Key::Right),
            Action::Mouse(Key::Middle),
            Action::DoubleClick,
            Action::Mouse(Key::Back),
            Action::Mouse(Key::Forward),
            Action::Mouse(Key::WheelUp),
            Action::Mouse(Key::WheelDown),
            Action::Mouse(Key::TiltLeft),
            Action::Mouse(Key::TiltRight),
            Action::ScrollMode,
        ],
    ),
    (
        "灵敏度",
        &[Action::DpiUp, Action::DpiDown, Action::CycleDpi, Action::CycleDpiBack],
    ),
    ("配置文件", &[Action::CycleProfile, Action::CycleLocalBack]),
    (
        "多媒体",
        &[
            Action::VolumeUp,
            Action::VolumeDown,
            Action::Mute,
            Action::PlayPause,
            Action::Previous,
            Action::Next,
        ],
    ),
    ("其他", &[Action::Disabled]),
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
            let color = if active {
                c.accent
            } else if custom {
                c.success
            } else {
                c.text
            };
            let stroke = color.opacity(
                if active {
                    1.
                } else if custom {
                    0.55
                } else {
                    0.20
                },
            );
            let dot = if active || custom { color } else { c.text_muted };
            lines.push((left, y, bend, x, target_y, stroke, dot, active));
            let button = gpui::base::Button::new(("key", i))
                .debug_selector(|| format!("key-{i}"))
                .accessibility_label(format!("{}，{label}", key.label()))
                .aria_toggled(active.into())
                .disabled(locked || self.pending)
                .max_w_full()
                .h(px(34.))
                .px(m.spacing.sm)
                .gap(m.spacing.md)
                .rounded_full()
                .border(m.border)
                .border_color(c.accent.opacity(if active { 0.24 } else { 0. }))
                .bg(c.accent.opacity(if active { 0.08 } else { 0. }))
                .text_size(ty.body.size)
                .line_height(ty.body.line_height)
                .font_weight(if active { ty.semibold } else { ty.medium })
                .text_color(if active || custom { color } else { color.opacity(0.88) })
                .when(!left, |el| el.flex_row_reverse())
                .when(locked, |el| el.opacity(theme.elevation.disabled_opacity))
                .when(!locked && !self.pending, |el| {
                    el.cursor_pointer()
                        .focus_visible(|s| s.shadow(m.focus_ring(c.focus)))
                        .hover(|s| s.bg(c.accent.opacity(0.10)))
                })
                .child(div().min_w_0().truncate().child(label))
                .child(
                    row()
                        .flex_shrink_0()
                        .justify_center()
                        .size(px(16.))
                        .rounded_full()
                        .when(active || custom, |el| el.bg(dot))
                        .child(div().size(px(8.)).rounded_full().bg(if active || custom {
                            c.canvas
                        } else {
                            c.text_muted
                        })),
                )
                .on_click(cx.listener(move |ui, _, _, cx| {
                    ui.edit_button = key;
                    cx.notify();
                }));
            labels.push(
                row()
                    .absolute()
                    .top(px(y - 17.))
                    .w(relative(0.25))
                    .when(left, |el| el.left_0().justify_end())
                    .when(!left, |el| el.right_0())
                    .child(button),
            );
        }
        let guides = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let center = bounds.center().x;
                for (left, y, bend, x, target_y, stroke, dot, active) in lines {
                    let inset = bounds.size.width * 0.25 - px(15.);
                    let start = if left {
                        bounds.left() + inset
                    } else {
                        bounds.right() - inset
                    };
                    let y = bounds.top() + px(y);
                    let end = point(center + px(x - 430.), bounds.top() + px(target_y));
                    let mut path = PathBuilder::stroke(px(if active { 1.6 } else { 1.1 }));
                    path.move_to(point(start, y));
                    path.line_to(point(center + px(bend - 430.), y));
                    path.line_to(end);
                    if let Ok(path) = path.build() {
                        window.paint_path(path, stroke);
                    }
                    let diameter = px(if active { 7. } else { 4.5 });
                    let marker = Bounds::centered_at(end, size(diameter, diameter));
                    window.paint_quad(fill(marker, dot).corner_radii(diameter * 0.5));
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full();

        Card::new()
            .py(m.spacing.lg)
            .px(m.spacing.xl)
            .items_center()
            .bg(c.inverse_surface)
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

    pub(super) fn buttons(&self, cx: &mut Context<Self>) -> Div {
        let board = &self.state.board;
        let button = self.edit_button;
        let theme = ThemeManager::current(cx);
        let m = &theme.metrics;
        let mut page = column().gap(m.padding).child(self.button_map(cx));
        let Some(&current) = board.bindings.get(&button).filter(|&&a| a != Action::Unknown) else {
            return page.child(
                Card::new().child(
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
        let mut actions = Section::new(button.label())
            .action(
                Button::new("restore-key")
                    .label("恢复默认")
                    .size(ButtonSize::Small)
                    .disabled(disabled)
                    .on_click(cx.listener(move |ui, _, _, cx| ui.assign(button.standard(), cx))),
            )
            .child(hint(note, cx));
        for &(name, items) in ACTIONS {
            let mut choices = Segmented::new((ElementId::from("assign"), name), current)
                .label(name)
                .chips(true)
                .wrap(true)
                .disabled(disabled)
                .on_change(cx.listener(|ui, &action, _, cx| ui.assign(action, cx)));
            for &action in items {
                choices = choices.option_disabled(
                    action.to_string(),
                    action,
                    action == Action::CycleLocalBack && button != Key::ScrollMode,
                );
            }
            actions = actions.child(column().gap(m.spacing.sm).child(hint(name, cx)).child(choices));
        }

        page = page.child(
            actions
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
                        .child(div().flex_1().min_w_0().child(TextInput::new(&self.keyboard)))
                        .child(
                            Button::new("set-key")
                                .label("绑定按键或组合键")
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
                        .child(div().flex_1().min_w_0().child(TextInput::new(&self.clutch_dpi)))
                        .child(
                            Button::new("set-clutch")
                                .label("按住切换 DPI")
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
        );
        let mut macros = row().flex_wrap().gap(m.spacing.md);
        for item in &self.state.library.macros {
            let id = item.id;
            macros = macros.child(
                Button::new(("bind-macro", id as usize))
                    .label(format!("{} · {}", item.name, item.playback))
                    .size(ButtonSize::Small)
                    .disabled(disabled)
                    .on_click(cx.listener(move |ui, _, _, cx| ui.assign(Action::Macro(id), cx))),
            );
        }
        page.child(
            Section::new("绑定宏")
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
                .child(macros),
        )
    }
}
