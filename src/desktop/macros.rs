use std::time::Instant;

use device_core::macros::{Input as Key, MAX_STEPS, Macro, Playback, key_code, parse_sequence};
use device_core::profiles::Edit;

use super::*;

#[derive(Default)]
pub(super) struct Recording {
    held:   Vec<Key>,
    tokens: Vec<String>,
    last:   Option<Instant>,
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
        for (i, down) in [m.control, m.shift, m.alt, m.platform].into_iter().enumerate() {
            self.press(Key::Key(0xE0 + i as u8), down);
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
        let count = if let Playback::Repeat(n) = self.mode { n } else { 3 };
        self.macro_name.update(cx, |s, cx| {
            s.set_value(m.map(|m| m.name.clone()).unwrap_or_default(), window, cx)
        });
        self.sequence.update(cx, |s, cx| {
            s.set_value(m.map(|m| m.sequence.clone()).unwrap_or_default(), window, cx)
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

    fn record(&mut self, window: &mut Window, cx: &mut Context<Self>, f: impl FnOnce(&mut Recording)) {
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
        column().child(
            Card::new()
                .child(
                    row()
                        .justify_between()
                        .child(title(format!("正在录制 · {n} 步"), cx))
                        .child(
                            Button::new("stop-record")
                                .variant(ButtonVariant::Primary)
                                .label("停止录制")
                                .on_click(cx.listener(|ui, _, window, cx| ui.stop_recording(window, cx))),
                        ),
                )
                .child(
                    div()
                        .id("record-area")
                        .track_focus(&self.capture_focus)
                        .h(px(240.))
                        .w_full()
                        .bg(ThemeManager::current(cx).colors.surface_muted)
                        .rounded_lg()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            column()
                                .gap_2()
                                .items_center()
                                .child(title("在这里按键、点击或滚动", cx))
                                .child(hint("按 Esc 或点击停止。切走窗口会停止录制并补齐松开动作。", cx)),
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
                        .capture_any_mouse_up(
                            cx.listener(|ui, e: &MouseUpEvent, w, cx| ui.record(w, cx, |r| r.mouse(e.button, false))),
                        )
                        .on_scroll(cx.listener(|ui, e: &ScrollEvent, w, cx| {
                            ui.record(w, cx, |r| {
                                let y = e.delta.pixel_delta(px(1.)).y;
                                if y != px(0.) {
                                    r.push(if y > px(0.) { "WheelUp" } else { "WheelDown" }.into())
                                }
                            })
                        })),
                ),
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

    pub(super) fn macro_actions(&self, cx: &mut Context<Self>) -> Div {
        let busy = self.pending || self.recording.is_some();
        row().gap(px(8.))
            .child(Button::new("clean-macros")
                .label("清理未用板载宏")
                .disabled(busy || self.state.board.macro_space.is_none())
                .on_click(cx.listener(|ui, _, window, cx| {
                    if let Some(space) = ui.state.board.macro_space {
                        ui.confirm_edit("清理未用板载宏",
                            format!("板载剩余 {space} 字节。清理本应用写入且未绑定的宏副本？会保留本地宏和配置直接引用的板载宏。"),
                            Edit::CleanMacros, window, cx);
                    }
                })))
            .child(Button::new("new-macro")
                .label("新建宏")
                .variant(ButtonVariant::Primary)
                .disabled(busy)
                .on_click(cx.listener(|ui, _, w, cx| ui.load_macro(0, w, cx))))
    }

    pub(super) fn macros(&self, cx: &mut Context<Self>) -> Div {
        if self.recording.is_some() {
            return self.capture_area(cx);
        }
        let library = &self.state.library;
        let theme = ThemeManager::current(cx);
        let mut list = Section::new("本地宏列表").px(px(20.)).flex_1();
        if library.macros.is_empty() {
            list = list
                .child(EmptyState::new("暂无本地宏").description("在右侧填写名称并录制步骤，保存后即可绑定到按键。"));
        }
        let mut rows = column().gap(px(8.));
        for m in &library.macros {
            let id = m.id;
            let mut playback = m.playback.to_string();
            if let Some((slot, _)) = self.state.board.local_macros.iter().find(|(_, local)| **local == id) {
                playback.push_str(&format!(" · 板载 #{slot}"));
            }
            rows = rows.child(
                gpui::base::Button::new(("macro", id as usize))
                    .accessibility_label(m.name.clone())
                    .disabled(self.pending)
                    .w_full()
                    .cursor_pointer()
                    .rounded(theme.metrics.radius.sm)
                    .focus_visible(|style| style.shadow(theme.metrics.focus_ring(theme.colors.focus)))
                    .child(
                        profiles::library_row(id == self.macro_id, cx).w_full().child(
                            column()
                                .w_full()
                                .gap(px(2.))
                                .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(m.name.clone()))
                                .child(
                                    hint(playback, cx)
                                        .text_size(px(11.))
                                        .font_family(theme.typography.mono_family.clone()),
                                ),
                        ),
                    )
                    .on_click(cx.listener(move |ui, _, w, cx| ui.load_macro(id, w, cx))),
            );
        }
        list = list.child(rows);
        let record = Button::new("record")
            .label("追加录制")
            .size(ButtonSize::Small)
            .disabled(self.pending)
            .on_click(cx.listener(|ui, _, window, cx| {
                ui.recording = Some(Recording::default());
                window.focus(&ui.capture_focus, cx);
                cx.notify()
            }));
        let save = Button::new("save-macro")
            .variant(ButtonVariant::Primary)
            .size(ButtonSize::Small)
            .label("保存到本机")
            .disabled(self.pending)
            .on_click(cx.listener(|ui, _, _, cx| ui.save_macro(cx)));
        let selected = library.macro_by_id(self.macro_id).ok();
        let name = selected.map_or_else(|| "新建宏".to_owned(), |m| m.name.clone());
        let mode = match self.mode {
            Playback::Repeat(_) => Playback::Repeat(3),
            mode => mode,
        };
        let label = match mode {
            Playback::Once => "单次播放",
            Playback::Repeat(_) => "重复指定次数",
            Playback::Hold => "按住循环",
            Playback::Toggle => "再次按下停止",
        };
        let menu = SelectMenu::single(
            "macro-playback",
            mode,
            cx.listener(|ui, mode: &Playback, _, cx| {
                ui.mode = *mode;
                cx.notify();
            }),
        )
        .option("once", "单次播放", Playback::Once)
        .option("repeat", "重复指定次数", Playback::Repeat(3))
        .option("hold", "按住循环", Playback::Hold)
        .option("toggle", "再次按下停止", Playback::Toggle);
        let playback = Select::new(Button::new("mode").label(label).disabled(self.pending), "播放方式").menu(menu);
        let mut form = Section::new(name)
            .px(px(20.))
            .flex_1()
            .action(row().gap(px(6.)).child(record).child(save))
            .child(
                row()
                    .gap(px(14.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(TextInput::new(&self.macro_name).disabled(self.pending)),
                    )
                    .child(playback),
            );
        if matches!(self.mode, Playback::Repeat(_)) {
            form = form.child(
                SettingRow::new(
                    "重复次数",
                    div()
                        .w(px(76.))
                        .child(TextInput::new(&self.repetitions).disabled(self.pending)),
                )
                .description("2～255 次"),
            );
        }
        form = form
            .child(TextArea::new(&self.sequence).height(px(150.)).disabled(self.pending))
            .child(
                column()
                    .gap(px(4.))
                    .child(hint(
                        "用空格或换行分隔步骤，例如 Ctrl+C 150ms Ctrl+V 或 +Ctrl +C 20ms -C -Ctrl。",
                        cx,
                    ))
                    .child(hint(
                        "M1～M5 为左、右、中、后退、前进。WheelUp / WheelDown 为滚轮上下。",
                        cx,
                    )),
            )
            .child(
                row()
                    .gap(px(8.))
                    .justify_between()
                    .child(hint("保存后在「按键映射」中绑定或重新绑定。", cx).min_w_0())
                    .when_some(selected, |row, m| {
                        let id = m.id;
                        row.child(
                            Button::new("delete-macro")
                                .label("删除")
                                .size(ButtonSize::Small)
                                .disabled(self.pending)
                                .on_click(cx.listener(move |ui, _, window, cx| {
                                    if let Ok(m) = ui.state.library.macro_by_id(id) {
                                        ui.confirm_edit(
                                            "删除本地宏",
                                            format!("删除「{}」？已写入鼠标的副本会保留。", m.name),
                                            Edit::DeleteMacro(id),
                                            window,
                                            cx,
                                        );
                                    }
                                })),
                        )
                    }),
            );
        row().items_stretch().gap(px(14.)).child(list).child(form)
    }
}

#[cfg(test)]
#[path = "../tests/desktop/macros.rs"]
mod tests;
