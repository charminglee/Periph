use device_core::keyboard::{Params, Rollover};

use super::*;
use crate::desktop::overview::{device_info, metric};
use crate::desktop::profiles::{library_header, library_row};

const RATES: [u16; 4] = [1000, 2000, 4000, 8000];

fn rollover(active: bool) -> &'static str {
    if active { "全键无冲" } else { "6 键无冲" }
}

pub(super) fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= 32 && !name.chars().any(char::is_control)
}

impl Periph {
    pub(super) fn keyboard_overview(
        &self,
        state: &KeyboardState,
        compact: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let mono = theme.typography.mono_family.clone();
        let keyboard = &self.keyboard;
        let disabled = keyboard.pending.is_some();
        let params = state.params;
        let firmware = keyboard.snapshot.firmware.as_deref().unwrap_or("—");
        let hero = Card::new()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(24.))
            .bg(rgb(0x111111))
            .min_h(px(230.))
            .px(px(if compact { 24. } else { 34. }))
            .py(px(26.))
            .child(
                device_info(
                    compact,
                    svg()
                        .data(include_bytes!("../../../assets/atk-wordmark.svg"))
                        .id("atk-wordmark")
                        .debug_selector(|| "atk-wordmark".to_owned())
                        .role(Role::Image)
                        .aria_label("ATK")
                        .w(px(42.))
                        .text_color(rgb(ATK_ORANGE)),
                )
                .child(
                    div()
                        .mt(px(10.))
                        .mb(px(8.))
                        .font_family(theme::DISPLAY)
                        .text_size(px(if compact { 24. } else { 30. }))
                        .line_height(relative(1.2))
                        .font_weight(FontWeight::BOLD)
                        .child(vendor_atk::MODEL),
                )
                .child(
                    hint("USB · 有线连接", cx)
                        .font_family(mono.clone())
                        .text_size(px(14.))
                        .line_height(px(21.)),
                )
                .child(
                    row()
                        .mt(px(24.))
                        .flex_wrap()
                        .gap(px(8.))
                        .child(StatusDot::new("atk-connected", "已连接").tone(StatusTone::Success))
                        .child(hint("已连接", cx).text_color(c.success))
                        .child(hint(format!("·  固件 v{firmware}"), cx)),
                ),
            )
            .child(
                img(keyboard.hero.clone())
                    .w(relative(0.49))
                    .h(px(178.))
                    .object_fit(ObjectFit::Contain),
            );

        let rates = RATES.map(|rate| {
            let active = rate == params.polling_hz;
            pill(format!("atk-rate-{rate}"), rate.to_string(), active, disabled, cx)
                .tab_stop(active)
                .font_family(mono.clone())
                .on_click(cx.listener(move |ui, _, _, cx| {
                    cx.stop_propagation();
                    if !active {
                        ui.submit_keyboard(
                            KeyboardCommand::SetParams(Params {
                                polling_hz: rate,
                                ..params
                            }),
                            cx,
                        );
                    }
                }))
        });
        let rates = choice_group("atk-rates", "轮询率", rates, window, cx)
            .gap(px(6.))
            .flex_wrap();
        let slots = [1, 2, 3, 4].map(|slot| {
            let active = slot == state.active_slot;
            pill(
                format!("atk-overview-slot-{slot}"),
                format!("板载 {slot}"),
                active,
                disabled,
                cx,
            )
            .tab_stop(active)
            .on_click(cx.listener(move |ui, _, window, cx| {
                cx.stop_propagation();
                if !active {
                    ui.switch_slot(slot, window, cx);
                }
            }))
        });
        let slots = choice_group("atk-overview-slots", "切换板载配置", slots, window, cx)
            .gap(px(6.))
            .flex_wrap();
        let detail = |text: String| hint(text, cx).font_family(mono.clone()).text_color(c.on_inverse_muted);
        column()
            .gap(px(12.))
            .child(hero.mb(px(2.)))
            .child(metric(
                ("go-polling", 1, "轮询率"),
                params.polling_hz.to_string(),
                Some(detail("Hz".into())),
                None,
                rates.into_any_element(),
                cx,
            ))
            .child(metric(
                ("go-profiles", 6, "当前配置"),
                keyboard.subtitle().to_owned(),
                None,
                Some(detail(format!("板载槽 {}", state.active_slot))),
                slots.into_any_element(),
                cx,
            ))
    }

    pub(super) fn keyboard_params(&self, params: Params, cx: &Context<Self>) -> Div {
        let theme = ThemeManager::current(cx);
        let disabled = self.keyboard.pending.is_some();
        let polling = Segmented::new("atk-polling", params.polling_hz)
            .label("轮询率")
            .full_width(true)
            .font_family(theme.typography.mono_family.clone())
            .options(RATES.map(|hz| (format!("{hz} Hz"), hz)))
            .disabled(disabled)
            .on_change(cx.listener(move |ui, &rate, _, cx| {
                ui.submit_keyboard(
                    KeyboardCommand::SetParams(Params {
                        polling_hz: rate,
                        ..params
                    }),
                    cx,
                );
            }));
        let mut switches = section("按键冲突与防误触");
        for (id, label, description, enabled, next) in [
            (
                "atk-win",
                "Win 键锁定",
                "锁定 Win 键，防止游戏中误触。",
                params.win_lock,
                Params {
                    win_lock: !params.win_lock,
                    ..params
                },
            ),
            (
                "atk-mistouch",
                "防误触模式",
                "减少桌面抖动或轴体公差引起的误触和断触。",
                params.anti_mistouch,
                Params {
                    anti_mistouch: !params.anti_mistouch,
                    ..params
                },
            ),
            (
                "atk-ai",
                "AI Match",
                "通过算法补偿轴体公差，减少断触。",
                params.ai_match,
                Params {
                    ai_match: !params.ai_match,
                    ..params
                },
            ),
        ] {
            switches = switches
                .child(
                    row()
                        .justify_between()
                        .gap(px(14.))
                        .child(column().gap(px(2.)).child(label).child(hint(description, cx)))
                        .child(switch(
                            id,
                            label,
                            enabled,
                            disabled,
                            cx.listener(move |ui, _, _, cx| ui.submit_keyboard(KeyboardCommand::SetParams(next), cx)),
                        )),
                )
                .child(Divider::new());
        }
        let nkro = Segmented::new("atk-nkro", params.nkro)
            .label("按键无冲模式")
            .full_width(true)
            .options([
                ("强制 6 键", Rollover::SixKeys),
                ("智能识别", Rollover::Auto),
                ("强制全键", Rollover::AllKeys),
            ])
            .disabled(disabled)
            .on_change(cx.listener(move |ui, &nkro, _, cx| {
                ui.submit_keyboard(KeyboardCommand::SetParams(Params { nkro, ..params }), cx);
            }));
        switches = switches.child(
            column()
                .gap(px(10.))
                .child(
                    row()
                        .justify_between()
                        .child("按键无冲模式")
                        .child(hint(format!("当前生效 · {}", rollover(params.nkro_active)), cx)),
                )
                .child(nkro)
                .child(hint("进入 BIOS 或使用较旧系统时，若按键失灵可切至「强制 6 键」。", cx)),
        );
        let sleep = [Some(1), Some(3), Some(5), Some(10), Some(30), None].map(|minutes| {
            let active = params.sleep_minutes == minutes;
            chip(
                format!("atk-sleep-{}", minutes.unwrap_or(0)),
                minutes.map_or("从不".to_owned(), |m| format!("{m} 分钟")),
                active,
                disabled,
                cx,
            )
            .on_click(cx.listener(move |ui, _, _, cx| {
                if !active {
                    ui.submit_keyboard(
                        KeyboardCommand::SetParams(Params {
                            sleep_minutes: minutes,
                            ..params
                        }),
                        cx,
                    );
                }
            }))
        });
        let sleep_card = section("硬件休眠")
            .flex_1()
            .child(row().flex_wrap().gap(px(8.)).children(sleep))
            .child(hint("键盘静置超过设定时长后进入低功耗休眠。", cx));
        let light = section("灯光节能")
            .flex_1()
            .child(switch_line(
                "熄屏同步熄灯",
                switch(
                    "atk-display-off",
                    "熄屏同步熄灯",
                    self.keyboard.snapshot.display_off,
                    true,
                    |_, _, _| {},
                ),
                cx,
            ))
            .child(hint(
                "当前固件尚未确认支持临时熄灯。为避免断开后亮度仍为零，此项暂不可用。",
                cx,
            ));
        column()
            .gap(px(14.))
            .child(
                section("轮询率")
                    .child(polling)
                    .child(hint("轮询率越高，输入延迟越低，CPU 占用也可能增加。", cx)),
            )
            .child(switches)
            .child(row().items_stretch().gap(px(14.)).child(sleep_card).child(light))
    }

    fn switch_slot(&mut self, slot: u8, window: &mut Window, cx: &mut Context<Self>) {
        let keyboard = &self.keyboard;
        let dirty = keyboard
            .snapshot
            .data
            .as_ref()
            .is_some_and(|s| keyboard.trigger.as_ref() != Some(&s.actuation));
        if dirty || !keyboard.paint.is_empty() || keyboard.editing_macro.is_some() {
            self.confirm_keyboard(
                "切换板载配置",
                "切换后会丢弃未保存的触发、逐键配色和宏编辑。继续切换？",
                KeyboardCommand::SelectSlot(slot),
                window,
                cx,
            );
        } else {
            self.submit_keyboard(KeyboardCommand::SelectSlot(slot), cx);
        }
    }

    pub(super) fn rename_slot(&mut self, cx: &mut Context<Self>) {
        let Some(slot) = self.keyboard.renaming else { return };
        let name = self.keyboard.slot_name.read(cx).value().trim().to_owned();
        if valid_name(&name) {
            self.submit_keyboard(KeyboardCommand::RenameSlot { slot, name }, cx);
        }
    }

    pub(super) fn keyboard_profiles(&self, state: &KeyboardState, cx: &Context<Self>) -> Div {
        let keyboard = &self.keyboard;
        let disabled = keyboard.pending.is_some();
        let header = library_header(
            "键盘板载配置",
            "键盘板载配置说明",
            "设置保存在键盘的四个板载槽中。切换时将重新读取当前槽，名称仅保存在本机。",
            cx,
        );
        let rows = keyboard.snapshot.slot_names.iter().enumerate().map(|(index, name)| {
            let slot = index as u8 + 1;
            let active = slot == state.active_slot;
            let line = library_row(active, cx).child(hint(format!("槽 {slot}"), cx));
            if keyboard.renaming == Some(slot) {
                let invalid = !valid_name(keyboard.slot_name.read(cx).value().trim());
                return line
                    .child(
                        div().flex_1().child(
                            TextInput::new(&keyboard.slot_name)
                                .surface(Surface::Inverse)
                                .disabled(disabled)
                                .invalid(invalid),
                        ),
                    )
                    .when(invalid, |el| el.child(hint("1～32 个字符", cx)))
                    .child(
                        Button::new("atk-confirm-name")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Small)
                            .icon_only(IconName::Check, "确认修改")
                            .disabled(disabled || invalid)
                            .on_click(cx.listener(|ui, _, _, cx| ui.rename_slot(cx))),
                    )
                    .child(
                        Button::new("atk-cancel-name")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Small)
                            .icon_only(IconName::X, "取消修改")
                            .disabled(disabled)
                            .on_click(cx.listener(|ui, _, _, cx| {
                                ui.keyboard.renaming = None;
                                cx.notify();
                            })),
                    );
            }
            let rename = Button::new(format!("atk-rename-{slot}"))
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Small)
                .icon_only(IconName::Pencil, "修改本地名称")
                .disabled(disabled)
                .on_click(cx.listener(move |ui, _, window, cx| {
                    ui.keyboard.renaming = Some(slot);
                    let value = ui.keyboard.snapshot.slot_names[index].clone();
                    ui.keyboard.slot_name.update(cx, |input, cx| {
                        input.set_value(value, window, cx);
                        input.focus(window, cx);
                        input.select_all(window, cx);
                    });
                    cx.notify();
                }));
            let select = if active {
                primary_button("atk-active", "生效中")
            } else {
                action_button(format!("atk-select-{slot}"), "切换")
            };
            line.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name.clone()),
            )
            .child(rename)
            .child(
                select
                    .size(ButtonSize::Small)
                    .disabled(active || disabled)
                    .on_click(cx.listener(move |ui, _, window, cx| ui.switch_slot(slot, window, cx))),
            )
        });
        column().child(card().child(header).child(column().gap(px(8.)).children(rows)))
    }
}
