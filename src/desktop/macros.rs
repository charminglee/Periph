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
            card()
                .child(
                    row()
                        .justify_between()
                        .child(title(format!("正在录制 · {n} 步"), cx))
                        .child(
                            primary_button("stop-record", "停止录制")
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
        let clean = action_button("clean-macros", "清理未用板载宏")
            .disabled(busy || self.state.board.macro_space.is_none())
            .on_click(cx.listener(|ui, _, window, cx| {
                if let Some(space) = ui.state.board.macro_space {
                    let prompt = format!(
                        "板载剩余 {space} 字节。清理本应用写入且未绑定的宏副本？\
                         会保留本地宏和配置直接引用的板载宏。"
                    );
                    ui.confirm_edit("清理未用板载宏", prompt, Edit::CleanMacros, window, cx);
                }
            }));
        row().gap(px(8.)).child(clean).child(
            primary_button("new-macro", "新建宏")
                .disabled(busy)
                .on_click(cx.listener(|ui, _, w, cx| ui.load_macro(0, w, cx))),
        )
    }

    pub(super) fn macros(&self, cx: &mut Context<Self>) -> Div {
        if self.recording.is_some() {
            return self.capture_area(cx);
        }
        let library = &self.state.library;
        let theme = ThemeManager::current(cx);
        let selected = library.macro_by_id(self.macro_id).ok();
        let help = profiles::library_help(
            "宏步骤说明",
            "用空格或换行分隔步骤，例如 Ctrl+C 150ms Ctrl+V 或 +Ctrl +C 20ms -C -Ctrl。\n\
             M1～M5 为左、右、中、后退、前进。WheelUp / WheelDown 为滚轮上下。\n\
             保存后在「按键映射」中绑定或重新绑定。",
            cx,
        );
        let actions = row().gap(px(6.)).child(help).when_some(selected, |row, m| {
            let id = m.id;
            row.child(
                profiles::library_delete("delete-macro", self.pending, cx).on_click(cx.listener(
                    move |ui, _, window, cx| {
                        if let Ok(m) = ui.state.library.macro_by_id(id) {
                            ui.confirm_edit(
                                "删除本地宏",
                                format!("删除「{}」？已写入鼠标的副本会保留。", m.name),
                                Edit::DeleteMacro(id),
                                window,
                                cx,
                            );
                        }
                    },
                )),
            )
        });
        let mut list = section("本地宏列表").flex_1().action(actions);
        let mut rows = column().gap(px(8.));
        for m in &library.macros {
            let id = m.id;
            let mut playback = match m.playback {
                Playback::Once => "单次播放".into(),
                mode => mode.to_string(),
            };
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
                                .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(m.name.clone()))
                                .child(
                                    hint(playback, cx)
                                        .truncate()
                                        .text_size(px(11.))
                                        .line_height(px(16.))
                                        .text_color(theme.colors.on_inverse_muted)
                                        .font_family(theme.typography.mono_family.clone()),
                                ),
                        ),
                    )
                    .on_click(cx.listener(move |ui, _, w, cx| ui.load_macro(id, w, cx))),
            );
        }
        list = if library.macros.is_empty() {
            list.child(EmptyState::new("暂无本地宏").description("在右侧填写名称并录制步骤，保存后即可绑定到按键。"))
        } else {
            list.child(rows)
        };
        let record = action_button("record", "追加录制")
            .disabled(self.pending)
            .on_click(cx.listener(|ui, _, window, cx| {
                ui.recording = Some(Recording::default());
                window.focus(&ui.capture_focus, cx);
                cx.notify()
            }));
        let save = primary_button("save-macro", "保存到本机")
            .disabled(self.pending)
            .on_click(cx.listener(|ui, _, _, cx| ui.save_macro(cx)));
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
        let pending = self.pending;
        let playback = Select::new(Button::new("mode").disabled(pending), "播放方式")
            .trigger_with(move |_, open, _, cx| {
                let theme = ThemeManager::current(cx);
                let c = theme.colors;
                let arrow = if open {
                    IconName::ChevronUp
                } else {
                    IconName::ChevronDown
                };
                row()
                    .debug_selector(|| "mode".into())
                    .w_full()
                    .h(px(34.))
                    .justify_between()
                    .pl(px(14.))
                    .pr(px(2.))
                    .rounded(theme.metrics.radius.sm)
                    .border_1()
                    .border_color(if open { c.focus } else { c.border })
                    .bg(c.canvas)
                    .text_size(px(12.))
                    .when(pending, |el| el.opacity(theme.elevation.disabled_opacity))
                    .when(!pending, |el| {
                        el.cursor_pointer().hover(|s| s.border_color(c.input_border))
                    })
                    .child(div().min_w_0().truncate().child(label))
                    .child(IconSource::from(arrow).render(px(14.), c.text))
            })
            .menu(menu);
        let mut fields = column().gap(px(10.)).child(
            row()
                .h(px(34.))
                .gap(px(14.))
                .child(
                    div().flex_1().min_w_0().child(
                        TextInput::new(&self.macro_name)
                            .surface(Surface::Inverse)
                            .disabled(self.pending),
                    ),
                )
                .child(div().flex_1().min_w_0().child(playback)),
        );
        if matches!(self.mode, Playback::Repeat(_)) {
            fields = fields.child(
                SettingRow::new(
                    "重复次数",
                    div().w(px(76.)).child(
                        TextInput::new(&self.repetitions)
                            .surface(Surface::Inverse)
                            .disabled(self.pending),
                    ),
                )
                .description("2～255 次"),
            );
        }
        let form = section(name)
            .flex_1()
            .min_h(px(283.))
            .action(row().gap(px(6.)).child(record).child(save))
            .child(fields.child(library_editor(&self.sequence, "宏步骤", self.pending, cx)));
        row().items_stretch().gap(px(14.)).child(list).child(form)
    }
}

#[cfg(test)]
#[path = "../tests/desktop/macros.rs"]
mod tests;
