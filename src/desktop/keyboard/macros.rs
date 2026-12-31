use device_core::keyboard::MacroMode::*;
use device_core::keyboard::MacroStep;
use vendor_atk::macros::{MAX_COUNT, parse_sequence};

use super::*;
use crate::desktop::macros::macro_card;
use crate::desktop::profiles::library_header;

const MODES: [(MacroMode, &str); 6] = [
    (StopOnRelease, "松开即停止"),
    (FinishRoundOnRelease, "松开后完成本轮停止"),
    (StopOnNextPress, "再次按下后停止"),
    (FinishRoundOnNextPress, "再次按下后完成本轮停止"),
    (Retrigger, "无停止条件 · 再次按下重触"),
    (NoStop, "无停止条件"),
];

pub(super) fn references(state: &KeyboardState, slot: u8) -> impl Iterator<Item=String> {
    [("基础层", &state.base), ("Fn 层", &state.function)]
        .into_iter()
        .flat_map(move |(layer, bindings)| {
            bindings
                .iter()
                .filter(move |(_, binding)| binding.raw == [0x77, slot - 1])
                .map(move |(name, _)| format!("{layer} {name}"))
        })
}

fn summary(steps: &[MacroStep]) -> String {
    let time: u32 = steps
        .iter()
        .filter_map(|step| match step {
            MacroStep::DelayMs(ms) => Some(u32::from(*ms)),
            _ => None,
        })
        .sum();
    let count = steps
        .iter()
        .filter(|step| !matches!(step, MacroStep::DelayMs(0)))
        .count();
    format!("{count} 步 / {time} ms")
}

impl Periph {
    pub(super) fn open_keyboard_macro(
        &mut self,
        slot: u8,
        combo: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let keyboard = &mut self.keyboard;
        let Some(state) = &keyboard.snapshot.data else { return };
        let Some(current) = state.macros.iter().find(|m| m.slot == slot) else {
            return;
        };
        if combo.is_some()
            && (!current.steps.is_empty()
                || keyboard.editing_macro.is_some()
                || references(state, slot).next().is_some())
        {
            return;
        }
        let Ok(text) = current.sequence() else { return };
        keyboard.editing_macro = Some(slot);
        keyboard.mode = current.mode.unwrap_or(NoStop);
        let name = &keyboard.snapshot.macro_names[usize::from(slot - 1)];
        let count = current.count.unwrap_or(1);
        keyboard.macro_name.update(cx, |input, cx| {
            input.set_value(combo.unwrap_or(name).to_owned(), window, cx)
        });
        keyboard.sequence.update(cx, |editor, cx| {
            editor.set_value(combo.unwrap_or(&text).to_owned(), window, cx)
        });
        keyboard
            .repetitions
            .update(cx, |input, cx| input.set_value(count.to_string(), window, cx));
        self.navigate(5, window, cx);
    }

    pub(super) fn keyboard_macros(
        &self,
        state: &KeyboardState,
        actions: &mut Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> Div {
        let keyboard = &self.keyboard;
        let disabled = keyboard.pending.is_some() || self.recording.is_some();
        let Some(slot) = keyboard.editing_macro else {
            let cards = state.macros.iter().map(|m| {
                let slot = m.slot;
                let label = &keyboard.snapshot.macro_names[usize::from(slot - 1)];
                let number = format!("M{slot}");
                let name = if m.steps.is_empty() || label == &number {
                    number
                } else {
                    format!("{number} · {label}")
                };
                let mode = MODES
                    .iter()
                    .find(|(mode, _)| Some(*mode) == m.mode)
                    .map_or("未知模式", |(_, name)| *name);
                let (summary, preview, locked) = match m.sequence() {
                    Ok(text) if text.is_empty() => (
                        format!("未配置 · 板载 M{slot}"),
                        "点击卡片开始录制或编辑步骤".into(),
                        false,
                    ),
                    Ok(text) => (format!("{mode} · {} · 板载 M{slot}", summary(&m.steps)), text, false),
                    Err(error) => (format!("只读 · 板载 M{slot}"), error.to_string(), true),
                };
                macro_card(
                    format!("atk-macro-{slot}"),
                    name,
                    summary,
                    preview,
                    disabled || locked,
                    cx,
                )
                .on_click(cx.listener(move |ui, _, window, cx| ui.open_keyboard_macro(slot, None, window, cx)))
            });
            return div().grid().grid_cols(2).w_full().gap(CARD_GAP).children(cards);
        };
        let c = ThemeManager::current(cx).colors;
        let name = keyboard.macro_name.read(cx).value().trim().to_owned();
        let sequence = keyboard.sequence.read(cx).value().trim().to_owned();
        let steps = parse_sequence(&sequence);
        let count = keyboard
            .repetitions
            .read(cx)
            .value()
            .trim()
            .parse::<u8>()
            .ok()
            .filter(|n| (1..=MAX_COUNT).contains(n));
        let valid_name = settings::valid_name(&name);
        let empty = sequence.is_empty();
        let existing = state.macros.iter().any(|m| m.slot == slot && !m.steps.is_empty());
        let can_save = !disabled && steps.is_ok() && if empty { existing } else { valid_name && count.is_some() };
        let command = KeyboardCommand::SaveMacro {
            slot,
            name,
            mode: keyboard.mode,
            count: count.unwrap_or(1),
            sequence,
        };
        let keys = references(state, slot).collect::<Vec<_>>().join("、");
        let warning = if keys.is_empty() {
            None
        } else if empty {
            Some(format!("清空 M{slot} 后，当前配置的 {keys} 将无法再播放这个宏。"))
        } else {
            Some(format!("保存 M{slot} 后，当前配置的 {keys} 将执行新步骤。"))
        };
        let confirm = warning.clone();
        *actions = Some(
            primary_button("atk-save-macro", "保存")
                .disabled(!can_save)
                .on_click(cx.listener(move |ui, _, window, cx| {
                    if let Some(prompt) = &confirm {
                        ui.confirm_keyboard(
                            if empty {
                                "清空已绑定宏"
                            } else {
                                "修改已绑定宏"
                            },
                            prompt.clone(),
                            command.clone(),
                            window,
                            cx,
                        );
                    } else if empty {
                        ui.confirm_keyboard(
                            "清空板载宏",
                            "该槽的步骤和本地名称将被清除。继续保存？",
                            command.clone(),
                            window,
                            cx,
                        );
                    } else {
                        ui.submit_keyboard(command.clone(), cx);
                    }
                }))
                .into_any_element(),
        );
        let modes = MODES.into_iter().enumerate().map(|(index, (mode, label))| {
            pill(format!("atk-stop-{index}"), label, keyboard.mode == mode, disabled, cx).on_click(cx.listener(
                move |ui, _, _, cx| {
                    ui.keyboard.mode = mode;
                    cx.notify();
                },
            ))
        });
        let options = row()
            .w_full()
            .flex_wrap()
            .gap(px(8.))
            .children(modes)
            .child(
                div().debug_selector(|| "atk-repeat-count".into()).w(px(76.)).child(
                    TextInput::new(&keyboard.repetitions)
                        .surface(Surface::Inverse)
                        .invalid(count.is_none())
                        .disabled(disabled),
                ),
            )
            .child(
                if count.is_some() {
                    hint("次", cx)
                } else {
                    hint(format!("1～{MAX_COUNT} 次"), cx).text_color(c.danger)
                },
            );
        let setup = card()
            .child(
                FormField::new(
                    "宏名称",
                    row()
                        .w_full()
                        .gap(px(10.))
                        .child(hint(format!("板载 M{slot}"), cx))
                        .child(
                            div().flex_1().child(
                                TextInput::new(&keyboard.macro_name)
                                    .surface(Surface::Inverse)
                                    .invalid(!valid_name)
                                    .disabled(disabled),
                            ),
                        )
                        .when(!valid_name, |el| {
                            el.child(hint("1～32 个字符", cx).text_color(c.danger))
                        }),
                )
                .label_width(px(64.)),
            )
            .child(FormField::new("播放方式", options).label_width(px(64.)));
        let header = library_header(
            "宏步骤",
            "宏步骤说明",
            "用空格或换行分隔步骤，例如 Ctrl+C 150ms Ctrl+V 或 +Ctrl +C 20ms -C -Ctrl。\n等待放在按键之后，最长 65278 ms。不支持滚轮。保存会写入所选板载宏槽，宏名称仅保存在本机。",
            cx,
        );
        let status = row().min_w_0().flex_1().gap(px(6.));
        let status = match steps {
            Ok(_) if empty => status.child(hint(if existing { "保存将清空此槽" } else { "0 步" }, cx)),
            Ok(steps) => status
                .child(StatusDot::new("atk-valid", "语法有效").tone(StatusTone::Success))
                .child(hint("语法有效", cx).text_color(c.success))
                .child(hint(summary(&steps), cx)),
            Err(error) => status
                .child(StatusDot::new("atk-invalid", "步骤有误").tone(StatusTone::Error))
                .child(hint(error.to_string(), cx).min_w_0().text_color(c.danger)),
        };
        column()
            .flex_grow_1()
            .gap(CARD_GAP)
            .child(setup)
            .when_some(warning, |el, text| {
                el.child(hint(text, cx).debug_selector(|| "atk-bound-macro".into()))
            })
            .child(self.macro_steps(header, status, cx))
    }
}
