use super::*;
use device_core::{
    Dpi,
    buttons::{Action, Button as Key},
    macros::Shortcut,
    profiles::Edit,
};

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

    pub(super) fn buttons(&self, cx: &mut Context<Self>) -> Div {
        let board = &self.state.board;
        let mut list = row().flex_wrap().gap_2();
        for (i, key) in Key::ALL.into_iter().enumerate() {
            let Some(action) = board.bindings.get(&key) else {
                continue;
            };
            let label = if let Some(m) = self.state.library.linked_macro(board, *action) {
                format!("宏 · {}", m.name)
            } else {
                action.to_string()
            };
            list = list.child(
                option(
                    ("key", i),
                    if matches!(action, Action::Mouse(b) | Action::RepeatTilt(b, _) if *b == key) {
                        label
                    } else {
                        format!("{}  ·  {}", key.label(), label)
                    },
                    key == self.edit_button,
                )
                .max_w_full()
                .disabled(key == Key::Left || *action == Action::Unknown || self.pending)
                .on_click(cx.listener(move |ui, _, _, cx| {
                    ui.edit_button = key;
                    cx.notify()
                })),
            );
        }
        let mut page = column().gap_4().child(
            group()
                .child(title(format!(
                    "板载配置 {} · 普通按键",
                    board.active.map_or("—".into(), |s| s.to_string())
                )))
                .child(list)
                .child(hint(board.error.clone().unwrap_or_else(|| {
                    match self.state.current_profile.and_then(|id| self.state.library.profile(id).ok()) {
                        Some(p) => format!("左键保留主点击。改键会写入当前槽，并同步到本地配置「{}」。", p.name),
                        None => "左键保留主点击。改键只写入当前槽。要同步到本地配置，请先在「配置文件」页切换到该配置。".into(),
                    }
                }))),
        );
        if !board.bindings.contains_key(&self.edit_button)
            || board.bindings[&self.edit_button] == Action::Unknown
        {
            return page;
        }
        let button = self.edit_button;
        let mut actions = row().flex_wrap().gap_2();
        for (i, action) in [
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
            Action::DpiUp,
            Action::DpiDown,
            Action::CycleDpi,
            Action::CycleDpiBack,
            Action::CycleProfile,
            Action::CycleLocalBack,
            Action::VolumeUp,
            Action::VolumeDown,
            Action::Mute,
            Action::PlayPause,
            Action::Previous,
            Action::Next,
            Action::Disabled,
        ]
        .into_iter()
        .enumerate()
        {
            if action == Action::CycleLocalBack && button != Key::ScrollMode {
                continue;
            }
            actions = actions.child(
                option(
                    ("assign", i),
                    action.to_string(),
                    board.bindings[&button] == action,
                )
                .disabled(self.pending)
                .on_click(cx.listener(move |ui, _, _, cx| ui.assign(action, cx))),
            );
        }
        page = page.child(
            group()
                .child(
                    row()
                        .justify_between()
                        .child(title(format!("{}的功能", button.label())))
                        .child(
                            Button::new("restore-key")
                                .label("恢复默认")
                                .disabled(self.pending)
                                .on_click(cx.listener(move |ui, _, _, cx| {
                                    ui.assign(button.standard(), cx)
                                })),
                        ),
                )
                .child(actions)
                .when(button == Key::ScrollMode, |g| {
                    g.child(hint(
                        "启用反向循环后，松开按键切到上一份本地配置，需要托盘后台运行。",
                    ))
                })
                .child(
                    row()
                        .gap_2()
                        .child("键盘")
                        .child(div().flex_1().child(Input::new(&self.keyboard)))
                        .child(
                            Button::new("set-key")
                                .label("绑定按键或组合键")
                                .disabled(self.pending)
                                .on_click(cx.listener(|ui, _, _, cx| {
                                    match Shortcut::parse(&ui.keyboard.read(cx).value()) {
                                        Ok(k) => ui.assign(Action::Keyboard(k), cx),
                                        Err(e) => {
                                            ui.message = Err(e.to_string());
                                            cx.notify()
                                        }
                                    }
                                })),
                        )
                        .child(div().w(px(86.)).child(Input::new(&self.clutch_dpi)))
                        .child(
                            Button::new("set-clutch")
                                .label("按住切换 DPI")
                                .disabled(self.pending)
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
        let mut macros = row().flex_wrap().gap_2();
        for m in &self.state.library.macros {
            let id = m.id;
            macros = macros.child(
                Button::new(("bind-macro", id as usize))
                    .label(format!("{} · {}", m.name, m.playback))
                    .disabled(self.pending)
                    .on_click(cx.listener(move |ui, _, _, cx| ui.assign(Action::Macro(id), cx))),
            );
        }
        page.child(
            group()
                .child(title("绑定宏"))
                .child(hint(if self.state.library.macros.is_empty() {
                    "先在「宏」页新建或录制宏。".into()
                } else {
                    format!(
                        "点击宏写入鼠标。{}",
                        board
                            .macro_space
                            .map(|n| format!("板载剩余 {n} 字节"))
                            .unwrap_or_default()
                    )
                }))
                .child(macros),
        )
    }
}
