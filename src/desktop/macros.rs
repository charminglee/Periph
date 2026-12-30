use std::time::Instant;

use device_core::macros::{Input as Key, MAX_STEPS, Macro, Playback, Step, key_code, parse_sequence};
use device_core::profiles::Edit;

use super::*;

fn sequence_stats(sequence: &str) -> Result<(usize, u32), String> {
    let steps = parse_sequence(sequence).map_err(|error| error.to_string())?;
    let duration = steps
        .iter()
        .map(|step| match step {
            Step::Wait(ms) => u32::from(*ms),
            _ => 0,
        })
        .sum();
    Ok((steps.len(), duration))
}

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
        self.editing_macro = Some(id);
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

    fn record(&mut self, event: &RecorderEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = self.recording.as_mut() else { return };
        match event {
            RecorderEvent::KeyDown(key) => {
                r.modifiers(key.modifiers);
                if let Some(k) = key_code(&key.key) {
                    r.press(Key::Key(k), true);
                }
            },
            RecorderEvent::KeyUp(key) => {
                if let Some(k) = key_code(&key.key) {
                    r.press(Key::Key(k), false);
                }
            },
            RecorderEvent::Modifiers(m) => r.modifiers(*m),
            RecorderEvent::MouseDown(button) => r.mouse(*button, true),
            RecorderEvent::MouseUp(button) => r.mouse(*button, false),
            RecorderEvent::Scroll(y) => r.push(if *y > px(0.) { "WheelUp" } else { "WheelDown" }.into()),
            RecorderEvent::Stop => return self.stop_recording(window, cx),
            _ => return,
        }
        if r.tokens.len() + r.held.len() * 2 + 10 >= MAX_STEPS {
            self.stop_recording(window, cx);
        }
        cx.notify();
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
                    KeyRecorder::new("record-area", &self.capture_focus, cx.listener(Self::record))
                        .label("宏录制")
                        .h(px(240.))
                        .child(
                            column()
                                .gap_2()
                                .items_center()
                                .child(title("在这里按键、点击或滚动", cx))
                                .child(hint("按 Esc 或点击停止。切走窗口会停止录制并补齐松开动作。", cx)),
                        ),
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
        let Some(id) = self.editing_macro else { return };
        self.edit(
            Edit::SaveMacro(Macro {
                id,
                name,
                playback,
                sequence,
            }),
            cx,
        )
    }

    fn delete_macro_button(&self, id: u32, cx: &Context<Self>) -> Button {
        Button::new(("delete-macro", id as usize))
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Small)
            .icon_only(IconName::Trash, "删除宏")
            .token_override(ButtonOverride {
                foreground: Some(ThemeManager::current(cx).colors.danger),
                ..Default::default()
            })
            .disabled(self.pending || self.recording.is_some())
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
            }))
    }

    pub(super) fn macro_actions(&self, cx: &Context<Self>) -> Div {
        let actions = row().gap(px(8.));
        if let Some(id) = self.editing_macro {
            return actions
                .when(id != 0, |row| row.child(self.delete_macro_button(id, cx)))
                .child(
                    primary_button("save-macro", "保存")
                        .disabled(self.pending || self.recording.is_some())
                        .on_click(cx.listener(|ui, _, _, cx| ui.save_macro(cx))),
                );
        }
        actions
            .when_some(self.state.board.macro_space, |row, space| {
                row.child(
                    Button::new("clean-macros")
                        .variant(ButtonVariant::Ghost)
                        .label("清理未用板载宏")
                        .disabled(self.pending)
                        .on_click(cx.listener(move |ui, _, window, cx| {
                            let prompt = format!(
                                "板载剩余 {space} 字节。清理本应用写入且未绑定的宏副本？\
                                 会保留本地宏和配置直接引用的板载宏。"
                            );
                            ui.confirm_edit("清理未用板载宏", prompt, Edit::CleanMacros, window, cx);
                        })),
                )
            })
            .child(
                primary_button("new-macro", "新建")
                    .icon(IconName::Plus)
                    .disabled(self.pending)
                    .on_click(cx.listener(|ui, _, window, cx| ui.load_macro(0, window, cx))),
            )
    }

    fn macro_grid(&self, compact: bool, cx: &Context<Self>) -> Div {
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let metrics = &theme.metrics;
        let macros = &self.state.library.macros;
        if macros.is_empty() {
            return column().flex_grow_1().child(
                card().flex_grow_1().justify_center().child(
                    EmptyState::new("暂无本地宏")
                        .image(IconSource::from(IconName::Code).render(metrics.control_height, c.text_muted))
                        .description("新建并录制宏步骤，保存后即可在「按键映射」中绑定到鼠标按键。"),
                ),
            );
        }
        let cards = macros.iter().map(|m| {
            let id = m.id;
            let playback = match m.playback {
                Playback::Once => "单次播放".into(),
                mode => mode.to_string(),
            };
            let mut summary = match sequence_stats(&m.sequence) {
                Ok((steps, ms)) => format!("{playback} · {steps} 步 / {ms} ms"),
                Err(_) => format!("{playback} · 步骤无效"),
            };
            if let Some((slot, _)) = self.state.board.local_macros.iter().find(|(_, local)| **local == id) {
                summary.push_str(&format!(" · 板载 #{slot}"));
            }
            let preview = m.sequence.split_whitespace().collect::<Vec<_>>().join(" ");
            let open = gpui::base::Button::new(("macro", id as usize))
                .debug_selector(|| format!("macro-{id}"))
                .accessibility_label(format!("编辑宏「{}」，{summary}", m.name))
                .disabled(self.pending)
                .w_full()
                .min_w_0()
                .flex_col()
                .items_stretch()
                .gap(px(14.))
                .px(px(20.))
                .py(px(18.))
                .rounded(metrics.radius.lg)
                .border(metrics.border)
                .border_color(c.rule)
                .bg(c.surface)
                .when(!self.pending, |el| {
                    el.cursor_pointer()
                        .hover(|s| s.bg(c.surface_muted).border_color(c.border))
                        .active(|s| s.bg(c.surface_pressed))
                        .focus_visible(|s| s.shadow(metrics.focus_ring(c.focus)))
                })
                .child(
                    column()
                        .pr(metrics.control_height)
                        .gap(px(4.))
                        .child(title(m.name.clone(), cx).truncate())
                        .child(hint(summary, cx).truncate()),
                )
                .child(
                    hint(preview, cx)
                        .truncate()
                        .font_family(theme.typography.mono_family.clone())
                        .rounded(metrics.radius.sm)
                        .bg(c.canvas)
                        .border(metrics.border)
                        .border_color(c.rule)
                        .px(metrics.spacing.lg)
                        .py(metrics.spacing.md),
                )
                .on_click(cx.listener(move |ui, _, window, cx| ui.load_macro(id, window, cx)));
            div().relative().min_w_0().child(open).child(
                div()
                    .absolute()
                    .top(px(14.))
                    .right(px(14.))
                    .occlude()
                    .child(self.delete_macro_button(id, cx)),
            )
        });
        div()
            .grid()
            .grid_cols(if compact { 1 } else { 2 })
            .w_full()
            .gap(px(14.))
            .children(cards)
    }

    fn macro_settings(&self, cx: &Context<Self>) -> Card {
        let disabled = self.pending || self.recording.is_some();
        let repeat = matches!(self.mode, Playback::Repeat(_));
        let mode = if repeat { Playback::Repeat(3) } else { self.mode };
        let playback = Segmented::new("macro-playback", mode)
            .label("播放方式")
            .chips(true)
            .option("单次播放", Playback::Once)
            .option("重复次数", Playback::Repeat(3))
            .option("按住循环", Playback::Hold)
            .option("开关循环", Playback::Toggle)
            .disabled(disabled)
            .on_change(cx.listener(|ui, &mode, _, cx| {
                ui.mode = mode;
                cx.notify();
            }));
        let choices = row()
            .w_full()
            .flex_wrap()
            .gap(px(12.))
            .child(playback)
            .when(repeat, |row| {
                row.child(
                    div().debug_selector(|| "repeat-count".into()).w(px(76.)).child(
                        TextInput::new(&self.repetitions)
                            .surface(Surface::Inverse)
                            .disabled(disabled),
                    ),
                )
                .child(hint("次", cx))
            });
        card()
            .child(
                FormField::new(
                    "宏名称",
                    TextInput::new(&self.macro_name)
                        .surface(Surface::Inverse)
                        .disabled(disabled),
                )
                .label_width(px(64.)),
            )
            .child(FormField::new("播放方式", choices).label_width(px(64.)))
    }

    pub(super) fn macros(&self, compact: bool, cx: &mut Context<Self>) -> Div {
        if self.editing_macro.is_none() {
            return self.macro_grid(compact, cx);
        }
        if self.recording.is_some() {
            return self.capture_area(cx);
        }
        let header = profiles::library_header(
            "宏步骤",
            "宏步骤说明",
            "用空格或换行分隔步骤，例如 Ctrl+C 150ms Ctrl+V 或 +Ctrl +C 20ms -C -Ctrl。\n\
             M1～M5 为左、右、中、后退、前进。WheelUp / WheelDown 为滚轮上下。\n\
             保存后在「按键映射」中绑定或重新绑定。",
            cx,
        );
        let record = action_button("record", "追加录制")
            .disabled(self.pending)
            .on_click(cx.listener(|ui, _, window, cx| {
                ui.recording = Some(Recording::default());
                window.focus(&ui.capture_focus, cx);
                cx.notify()
            }));
        let steps = card()
            .flex_grow_1()
            .child(header.child(record))
            .child(library_editor(&self.sequence, "宏步骤输入框", self.pending, cx).flex_grow_1());
        column()
            .flex_grow_1()
            .gap(px(14.))
            .child(self.macro_settings(cx))
            .child(steps)
    }
}

#[cfg(test)]
#[path = "../tests/desktop/macros.rs"]
mod tests;
