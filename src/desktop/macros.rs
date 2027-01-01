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

pub(super) fn macro_card(
    id: String,
    name: String,
    summary: String,
    preview: String,
    disabled: bool,
    cx: &App,
) -> gpui::base::Button {
    let theme = ThemeManager::current(cx);
    let c = theme.colors;
    let metrics = &theme.metrics;
    gpui::base::Button::new(id.clone())
        .debug_selector(|| id.clone())
        .accessibility_label(format!("编辑宏「{}」，{summary}", name))
        .disabled(disabled)
        .w_full()
        .min_w_0()
        .flex_col()
        .items_stretch()
        .gap(CARD_GAP)
        .px(CARD_X)
        .py(CARD_Y)
        .rounded(metrics.radius.lg)
        .border(metrics.border)
        .border_color(c.rule)
        .bg(c.surface)
        .when(!disabled, |el| {
            el.cursor_pointer()
                .hover(|s| s.bg(c.surface_muted).border_color(c.border))
                .active(|s| s.bg(c.surface_pressed))
                .focus_visible(|s| s.shadow(metrics.focus_ring(c.focus)))
        })
        .child(
            column()
                .pr(metrics.control_height)
                .gap(px(4.))
                .child(title(name, cx).truncate())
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
}

impl Periph {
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

    fn active_sequence(&self) -> &Entity<TextareaState> {
        if self.device == Device::Keyboard {
            &self.keyboard.sequence
        } else {
            &self.sequence
        }
    }

    fn append_steps(&self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.active_sequence().update(cx, |state, cx| {
            let current = state.value();
            let end = current.len();
            let space = if current.is_empty() || current.ends_with(char::is_whitespace) {
                ""
            } else {
                " "
            };
            state.set_selected_range(end..end, cx);
            state.insert(format!("{space}{text}"), window, cx);
        });
    }

    pub(super) fn stop_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(recording) = self.recording.take() else {
            return;
        };
        let text = recording.finish();
        if !text.is_empty() {
            self.append_steps(&text, window, cx);
        }
        if self.device == Device::Mouse {
            self.message = Ok("录制已停止，可编辑步骤后保存".into());
        }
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
            RecorderEvent::Scroll(y) if self.device == Device::Mouse => {
                r.push(if *y > px(0.) { "WheelUp" } else { "WheelDown" }.into())
            },
            RecorderEvent::Stop => return self.stop_recording(window, cx),
            _ => return,
        }
        if r.tokens.len() + r.held.len() * 2 + 10 >= MAX_STEPS {
            self.stop_recording(window, cx);
        }
        cx.notify();
    }

    fn capture_area(&self, recording: &Recording, cx: &Context<Self>) -> KeyRecorder {
        let theme = ThemeManager::current(cx);
        let count = recording.tokens.len();
        let preview = recording.tokens[count.saturating_sub(10)..].join(" ");
        KeyRecorder::new("record-area", &self.capture_focus, cx.listener(Self::record))
            .label("宏录制")
            .h(px(74.))
            .px(theme.metrics.padding)
            .border(theme.metrics.border)
            .border_color(theme.colors.danger.opacity(0.4))
            .bg(theme.colors.danger.opacity(0.06))
            .child(
                column()
                    .w_full()
                    .gap(px(6.))
                    .child(
                        row()
                            .gap(px(10.))
                            .child(title(format!("正在录制 · {count} 步"), cx).text_color(theme.colors.danger))
                            .child(
                                hint(preview, cx)
                                    .flex_1()
                                    .truncate()
                                    .font_family(theme.typography.mono_family.clone()),
                            ),
                    )
                    .child(hint(
                        if self.device == Device::Keyboard {
                            "在此区域按键或点击鼠标。按 Esc 或切走窗口会停止录制并补齐松开动作。"
                        } else {
                            "在此区域按键、点击或滚动。按 Esc 或切走窗口会停止录制并补齐松开动作。"
                        },
                        cx,
                    )),
            )
    }

    fn macro_playback(&self, cx: &App) -> Option<Playback> {
        match self.mode {
            Playback::Repeat(_) => self
                .repetitions
                .read(cx)
                .value()
                .trim()
                .parse::<u8>()
                .ok()
                .filter(|&n| n >= 2)
                .map(Playback::Repeat),
            mode => Some(mode),
        }
    }

    fn save_macro(&mut self, cx: &mut Context<Self>) {
        let (Some(id), Some(playback)) = (self.editing_macro, self.macro_playback(cx)) else {
            return;
        };
        let sequence = self.sequence.read(cx).value().trim().to_string();
        if parse_sequence(&sequence).is_err() {
            return;
        }
        let name = self.macro_name.read(cx).value().trim().to_string();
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
            let open = macro_card(
                format!("macro-{id}"),
                m.name.clone(),
                summary,
                preview,
                self.pending,
                cx,
            )
            .on_click(cx.listener(move |ui, _, window, cx| ui.load_macro(id, window, cx)));
            div().relative().min_w_0().child(open).child(
                div()
                    .absolute()
                    .top(CARD_Y + metrics.border)
                    .right(CARD_X + metrics.border)
                    .occlude()
                    .child(self.delete_macro_button(id, cx)),
            )
        });
        div()
            .grid()
            .grid_cols(if compact { 1 } else { 2 })
            .w_full()
            .gap(CARD_GAP)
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
                let invalid = self.macro_playback(cx).is_none();
                row.child(
                    div().debug_selector(|| "repeat-count".into()).w(px(76.)).child(
                        TextInput::new(&self.repetitions)
                            .surface(Surface::Inverse)
                            .invalid(invalid)
                            .disabled(disabled),
                    ),
                )
                .child(
                    if invalid {
                        hint("2～255 次", cx).text_color(ThemeManager::current(cx).colors.danger)
                    } else {
                        hint("次", cx)
                    },
                )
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

    fn step_shortcuts(&self, disabled: bool, cx: &Context<Self>) -> Div {
        let tokens = if self.device == Device::Keyboard {
            ["50ms", "150ms", "M1", "M2", "M3", "M4", "Ctrl+C"]
        } else {
            ["50ms", "150ms", "M1", "M2", "WheelUp", "WheelDown", "Ctrl+C"]
        };
        let buttons = tokens.map(|token| {
            action_button(format!("insert-{token}"), format!("+{token}"))
                .size(ButtonSize::Compact)
                .disabled(disabled)
                .on_click(cx.listener(move |ui, _, window, cx| ui.append_steps(token, window, cx)))
        });
        row()
            .justify_between()
            .flex_wrap()
            .gap(px(6.))
            .child(row().gap(px(6.)).child(hint("快捷插入", cx)).children(buttons))
            .child(hint("M1～M5 为左、右、中、后退、前进", cx))
    }

    pub(super) fn macro_steps(&self, header: Div, status: Div, cx: &mut Context<Self>) -> Card {
        let pending = if self.device == Device::Keyboard {
            self.keyboard.pending.is_some()
        } else {
            self.pending
        };
        let disabled = pending || self.recording.is_some();
        let clear = Button::new("clear-sequence")
            .label("清空")
            .variant(ButtonVariant::Ghost)
            .disabled(disabled || self.active_sequence().read(cx).value().is_empty())
            .on_click(cx.listener(|ui, _, window, cx| {
                ui.active_sequence()
                    .update(cx, |state, cx| state.replace_all("", window, cx));
            }));
        let record = if self.recording.is_some() {
            primary_button("stop-record", "停止录制")
                .on_click(cx.listener(|ui, _, window, cx| ui.stop_recording(window, cx)))
        } else {
            action_button("record", "追加录制")
                .child(StatusDot::new("record-dot", "录制").tone(StatusTone::Error))
                .disabled(pending)
                .on_click(cx.listener(|ui, _, window, cx| {
                    ui.recording = Some(Recording::default());
                    window.focus(&ui.capture_focus, cx);
                    cx.notify();
                }))
        };
        card()
            .flex_grow_1()
            .child(
                row()
                    .gap(px(10.))
                    .child(header)
                    .child(status)
                    .child(clear)
                    .child(record),
            )
            .when_some(self.recording.as_ref(), |card, r| card.child(self.capture_area(r, cx)))
            .child(
                library_editor(self.active_sequence(), "宏步骤输入框", disabled, cx)
                    .h(px(120.))
                    .flex_grow_1(),
            )
            .child(self.step_shortcuts(disabled, cx))
    }

    pub(super) fn macros(&self, compact: bool, cx: &mut Context<Self>) -> (Div, Div) {
        let Some(id) = self.editing_macro else {
            let new = primary_button("new-macro", "新建")
                .icon(IconName::Plus)
                .disabled(self.pending)
                .on_click(cx.listener(|ui, _, window, cx| ui.load_macro(0, window, cx)));
            return (row().child(new), self.macro_grid(compact, cx));
        };
        let theme = ThemeManager::current(cx);
        let disabled = self.pending || self.recording.is_some();
        let text = self.sequence.read(cx).value();
        let sequence = text.trim();
        let stats = sequence_stats(sequence);
        let can_save = !disabled
            && stats.is_ok()
            && !self.macro_name.read(cx).value().trim().is_empty()
            && self.macro_playback(cx).is_some();
        let toolbar = row()
            .gap(px(8.))
            .when(id != 0, |row| row.child(self.delete_macro_button(id, cx)))
            .child(
                primary_button("save-macro", "保存")
                    .disabled(!can_save)
                    .on_click(cx.listener(|ui, _, _, cx| ui.save_macro(cx))),
            );
        let status = row().min_w_0().flex_1().gap(px(6.));
        let status = match stats {
            Ok((steps, ms)) => status
                .child(StatusDot::new("steps-valid", "语法有效").tone(StatusTone::Success))
                .child(hint("语法有效", cx).text_color(theme.colors.success))
                .child(hint(format!("{steps} / {MAX_STEPS} 步 · 约 {ms} ms"), cx)),
            Err(_) if sequence.is_empty() => status.child(hint(format!("0 / {MAX_STEPS} 步"), cx)),
            Err(error) => status
                .child(StatusDot::new("steps-invalid", "步骤有误").tone(StatusTone::Error))
                .child(hint(error, cx).min_w_0().truncate().text_color(theme.colors.danger)),
        };
        let header = profiles::library_header(
            "宏步骤",
            "宏步骤说明",
            "用空格或换行分隔步骤，例如 Ctrl+C 150ms Ctrl+V 或 +Ctrl +C 20ms -C -Ctrl。\n\
             等待时间为 1～65535 ms。WheelUp / WheelDown 表示滚轮向上或向下。\n\
             宏默认保存到本机，由托盘后台执行。将配置写入板载时，会一并写入该配置绑定的宏。",
            cx,
        );
        let steps = self.macro_steps(header, status, cx);
        let editor = column()
            .flex_grow_1()
            .gap(CARD_GAP)
            .child(self.macro_settings(cx))
            .child(steps);
        (toolbar, editor)
    }
}

#[cfg(test)]
#[path = "../tests/desktop/macros.rs"]
mod tests;
