use super::*;
use device_core::{
    macros::{Input as Key, MAX_STEPS, Macro, Playback, key_code, parse_sequence},
    profiles::Edit,
};
use std::time::Instant;

#[derive(Default)]
pub(super) struct Recording {
    held: Vec<Key>,
    tokens: Vec<String>,
    last: Option<Instant>,
}

impl Recording {
    fn push(&mut self, token: String) {
        let now = Instant::now();
        if let Some(last) = self.last.replace(now) {
            let ms = now.duration_since(last).as_millis().clamp(1, 65535);
            self.tokens.push(format!("{ms}ms"));
        }
        self.tokens.push(token);
    }

    fn press(&mut self, key: Key, down: bool) {
        if down {
            if self.held.contains(&key) {
                return;
            }
            self.held.push(key);
            self.push(format!("+{key}"));
        } else if let Some(pos) = self.held.iter().position(|k| *k == key) {
            self.held.remove(pos);
            self.push(format!("-{key}"));
        }
    }

    fn modifiers(&mut self, m: Modifiers) {
        for (i, down) in [m.control, m.shift, m.alt, m.platform]
            .into_iter()
            .enumerate()
        {
            self.press(Key::Key(0xe0 + i as u8), down);
        }
    }

    fn mouse(&mut self, button: MouseButton, down: bool) {
        let id = match button {
            MouseButton::Left => 1,
            MouseButton::Right => 2,
            MouseButton::Middle => 3,
            MouseButton::Navigate(NavigationDirection::Back) => 4,
            MouseButton::Navigate(NavigationDirection::Forward) => 5,
        };
        self.press(Key::Mouse(id), down);
    }

    fn finish(mut self) -> String {
        while let Some(key) = self.held.last().copied() {
            self.press(key, false);
        }
        self.tokens.join(" ")
    }
}

impl Center {
    pub(super) fn load_macro(&mut self, id: u32, window: &mut Window, cx: &mut Context<Self>) {
        let m = self.state.library.macro_by_id(id).ok();
        self.macro_id = id;
        self.mode = m.map(|m| m.playback).unwrap_or_default();
        let count = if let Playback::Repeat(n) = self.mode {
            n
        } else {
            3
        };
        self.macro_name.update(cx, |s, cx| {
            s.set_value(m.map(|m| m.name.clone()).unwrap_or_default(), window, cx)
        });
        self.sequence.update(cx, |s, cx| {
            s.set_value(
                m.map(|m| m.sequence.clone()).unwrap_or_default(),
                window,
                cx,
            )
        });
        self.repetitions
            .update(cx, |s, cx| s.set_value(count.to_string(), window, cx));
        cx.notify();
    }

    pub(super) fn stop_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(recording) = self.recording.take() else {
            return;
        };
        let text = recording.finish();
        if !text.is_empty() {
            self.sequence.update(cx, |state, cx| {
                let value = format!("{} {text}", state.value());
                state.set_value(value.trim().to_string(), window, cx)
            });
        }
        self.message = Ok("录制已停止，可编辑步骤后保存".into());
        cx.notify();
    }

    fn record(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Recording),
    ) {
        if let Some(r) = self.recording.as_mut()
            && self.capture_focus.is_focused(window)
        {
            f(r);
            if r.tokens.len() + r.held.len() * 2 + 10 >= MAX_STEPS {
                self.stop_recording(window, cx);
            }
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn capture_area(&self, cx: &mut Context<Self>) -> Div {
        let n = self.recording.as_ref().map_or(0, |r| r.tokens.len());
        group()
            .child(
                row()
                    .justify_between()
                    .child(title(format!("正在录制 · {n} 步")))
                    .child(
                        Button::new("stop-record")
                            .primary()
                            .label("停止录制")
                            .on_click(
                                cx.listener(|ui, _, window, cx| ui.stop_recording(window, cx)),
                            ),
                    ),
            )
            .child(
                div()
                    .id("record-area")
                    .track_focus(&self.capture_focus)
                    .h(px(240.))
                    .w_full()
                    .bg(rgb(TINT))
                    .rounded_lg()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        column()
                            .gap_2()
                            .items_center()
                            .child(title("在这里按键、点击或滚动"))
                            .child(hint(
                                "按 Esc 或点击停止。切走窗口会停止录制并补齐松开动作。",
                            )),
                    )
                    .on_key_down(cx.listener(|ui, e: &KeyDownEvent, window, cx| {
                        if e.keystroke.key == "escape" {
                            ui.stop_recording(window, cx);
                            cx.stop_propagation();
                        } else if !e.is_held {
                            ui.record(window, cx, |r| {
                                r.modifiers(e.keystroke.modifiers);
                                if let Some(k) = key_code(&e.keystroke.key) {
                                    r.press(Key::Key(k), true)
                                }
                            });
                        }
                    }))
                    .on_key_up(cx.listener(|ui, e: &KeyUpEvent, w, cx| {
                        ui.record(w, cx, |r| {
                            if let Some(k) = key_code(&e.keystroke.key) {
                                r.press(Key::Key(k), false)
                            }
                        });
                    }))
                    .on_modifiers_changed(cx.listener(|ui, e: &ModifiersChangedEvent, w, cx| {
                        ui.record(w, cx, |r| r.modifiers(e.modifiers))
                    }))
                    .on_any_mouse_down(cx.listener(|ui, e: &MouseDownEvent, w, cx| {
                        w.prevent_default();
                        ui.record(w, cx, |r| r.mouse(e.button, true));
                    }))
                    .capture_any_mouse_up(cx.listener(|ui, e: &MouseUpEvent, w, cx| {
                        ui.record(w, cx, |r| r.mouse(e.button, false))
                    }))
                    .on_scroll(cx.listener(|ui, e: &ScrollEvent, w, cx| {
                        ui.record(w, cx, |r| {
                            let y = e.delta.pixel_delta(px(1.)).y;
                            if y != px(0.) {
                                r.push(if y > px(0.) { "WheelUp" } else { "WheelDown" }.into())
                            }
                        })
                    })),
            )
    }

    fn save_macro(&mut self, cx: &mut Context<Self>) {
        let sequence = self.sequence.read(cx).value().trim().to_string();
        if let Err(e) = parse_sequence(&sequence) {
            self.message = Err(e.to_string());
            cx.notify();
            return;
        }
        let playback = if matches!(self.mode, Playback::Repeat(_)) {
            let Ok(n @ 2..=255) = self.repetitions.read(cx).value().trim().parse::<u8>() else {
                self.message = Err("重复次数应为 2～255".into());
                cx.notify();
                return;
            };
            Playback::Repeat(n)
        } else {
            self.mode
        };
        let name = self.macro_name.read(cx).value().trim().to_string();
        self.edit(
            Edit::SaveMacro(Macro {
                id: self.macro_id,
                name,
                playback,
                sequence,
            }),
            cx,
        )
    }

    pub(super) fn macros(&self, cx: &mut Context<Self>) -> Div {
        if self.recording.is_some() {
            return self.capture_area(cx);
        }
        let mut list = row().gap_2().flex_wrap().child(
            option("new-macro", "新建宏", self.macro_id == 0)
                .disabled(self.pending)
                .on_click(cx.listener(|ui, _, w, cx| ui.load_macro(0, w, cx))),
        );
        for m in &self.state.library.macros {
            let id = m.id;
            list = list.child(
                option(("macro", id as usize), m.name.clone(), id == self.macro_id)
                    .disabled(self.pending)
                    .on_click(cx.listener(move |ui, _, w, cx| ui.load_macro(id, w, cx))),
            );
        }
        let mut modes = row().gap_2().flex_wrap();
        for (i, (mode, label)) in [
            (Playback::Once, "单次"),
            (Playback::Repeat(3), "重复"),
            (Playback::Hold, "按住循环"),
            (Playback::Toggle, "再次按下停止"),
        ]
        .into_iter()
        .enumerate()
        {
            modes = modes.child(
                option(
                    ("mode", i),
                    label,
                    std::mem::discriminant(&mode) == std::mem::discriminant(&self.mode),
                )
                .on_click(cx.listener(move |ui, _, _, cx| {
                    ui.mode = mode;
                    cx.notify()
                })),
            );
            if i == 1 && matches!(self.mode, Playback::Repeat(_)) {
                modes = modes
                    .child(div().w(px(66.)).child(Input::new(&self.repetitions)))
                    .child("次")
            }
        }
        let record = Button::new("record")
            .label("追加录制")
            .disabled(self.pending)
            .on_click(cx.listener(|ui, _, window, cx| {
                ui.recording = Some(Recording::default());
                window.focus(&ui.capture_focus, cx);
                cx.notify()
            }));
        let mut actions = row().gap_2().child(
            Button::new("save-macro")
                .primary()
                .label("保存到本机")
                .disabled(self.pending)
                .on_click(cx.listener(|ui, _, _, cx| ui.save_macro(cx))),
        );
        if self.macro_id != 0 {
            actions = actions.child(
                Button::new("delete-macro")
                    .label("删除")
                    .disabled(self.pending)
                    .on_click(cx.listener(|ui, _, _, cx| {
                        ui.confirm = Some((
                            "删除选中的本地宏？已写入鼠标的副本会保留。".into(),
                            Edit::DeleteMacro(ui.macro_id),
                        ));
                        cx.notify()
                    })),
            );
        }
        if let Some(space) = self.state.board.macro_space {
            list = list.child(
                Button::new("clean-macros")
                    .label("清理未用板载宏")
                    .disabled(self.pending)
                    .on_click(cx.listener(move |ui, _, _, cx| {
                        ui.confirm = Some((
                            format!("板载剩余 {space} 字节。清理本应用写入且未绑定的宏副本？会保留本地宏和配置直接引用的板载宏。"),
                            Edit::CleanMacros,
                        ));
                        cx.notify()
                    })),
            );
        }
        let form = group()
            .child(
                row()
                    .gap_3()
                    .child("名称")
                    .child(div().flex_1().child(Input::new(&self.macro_name))),
            )
            .child(modes)
            .child(rule())
            .child(row().justify_between().child(title("宏步骤")).child(record))
            .child(Textarea::new(&self.sequence).h(px(98.)))
            .child(
                column()
                    .gap_1()
                    .child(hint(
                        "用空格或换行分隔步骤，如 Ctrl+C 150ms Ctrl+V 或 +Ctrl +C 20ms -C -Ctrl",
                    ))
                    .child(hint(
                        "M1～M5 为左、右、中、后退、前进。WheelUp / WheelDown 为滚轮上下。",
                    )),
            )
            .child(actions.child(hint("保存后在「按键映射」中绑定或重新绑定。")));
        column().gap_4().child(group().child(list)).child(form)
    }
}

#[cfg(test)]
mod tests {
    use super::{Key, Modifiers, MouseButton, Recording, parse_sequence};

    #[test]
    fn discards_repeat_and_releases_held_inputs_when_recording_stops() {
        let mut r = Recording::default();
        r.modifiers(Modifiers {
            control: true,
            ..Default::default()
        });
        r.press(Key::Key(6), true);
        r.press(Key::Key(6), true);
        r.mouse(MouseButton::Left, true);
        r.mouse(MouseButton::Right, false);
        let text = r.finish();
        let actions: Vec<_> = text
            .split_whitespace()
            .filter(|s| !s.ends_with("ms"))
            .collect();
        assert_eq!(actions, ["+Ctrl", "+C", "+M1", "-M1", "-C", "-Ctrl"]);
        assert!(parse_sequence(&text).is_ok());
    }
}
