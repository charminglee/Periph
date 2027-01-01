mod actuation;
mod keymap;
mod lighting;
mod macros;
mod settings;

use std::collections::{BTreeMap, BTreeSet};

use device_core::keyboard::{Actuation, KeyboardCommand, KeyboardSnapshot, KeyboardState, Layer, LightZone, MacroMode};
use periph::theme::ATK_ORANGE;
use vendor_atk::RestartTarget;
use vendor_atk::layout::KEYS;

use super::*;

pub(super) const PAGES: [&str; 9] = [
    "设备概览",
    "参数",
    "触发",
    "按键映射",
    "灯光",
    "宏",
    "配置文件",
    "键盘测试",
    CUSTOM_TITLE,
];
pub(super) const TEST_PAGE: usize = 7;

pub(super) struct Keyboard {
    pub(super) page: usize,
    snapshot: KeyboardSnapshot,
    pub(super) pending: Option<KeyboardCommand>,
    send: mpsc::Sender<(u64, KeyboardCommand)>,
    pub(super) thumbnail: Arc<Image>,
    pub(super) hero: Arc<Image>,
    trigger: Option<Actuation>,
    selected: BTreeSet<&'static str>,
    sliders: [Entity<SliderState>; 5],
    layer: Layer,
    key: &'static str,
    zone: LightZone,
    brightness: Entity<SliderState>,
    speed: Entity<SliderState>,
    color: Entity<InputState>,
    paint: BTreeMap<String, [u8; 3]>,
    pub(super) editing_macro: Option<u8>,
    pub(super) macro_name: Entity<InputState>,
    pub(super) sequence: Entity<TextareaState>,
    mode: MacroMode,
    repetitions: Entity<InputState>,
    renaming: Option<u8>,
    slot_name: Entity<InputState>,
}

impl Keyboard {
    pub(super) fn new(
        send: mpsc::Sender<(u64, KeyboardCommand)>,
        window: &mut Window,
        cx: &mut Context<Periph>,
    ) -> Self {
        let mut input = |label, cx: &mut Context<Periph>| {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(label));
            cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })
            .detach();
            input
        };
        let macro_name = input("输入宏名称", cx);
        let repetitions = input("1～249", cx);
        let slot_name = input("板载配置名称", cx);
        let color = input("#FF4F00", cx);
        cx.subscribe(&slot_name, |ui, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                ui.rename_slot(cx);
            }
        })
        .detach();
        cx.subscribe(&color, |ui, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                ui.apply_keyboard_color(cx);
            }
        })
        .detach();
        let sequence = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Ctrl+C 150ms Ctrl+V\n用空格或换行分隔步骤，+ 表示按下，- 表示松开。")
        });
        cx.subscribe(&sequence, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        Self {
            send,
            page: 0,
            snapshot: KeyboardSnapshot::default(),
            pending: None,
            thumbnail: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../../../assets/nothing68-500.png").to_vec(),
            )),
            hero: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../../../assets/nothing68-hero.png").to_vec(),
            )),
            trigger: None,
            selected: BTreeSet::from(["W", "A", "S", "D"]),
            sliders: actuation::sliders(window, cx),
            layer: Layer::Base,
            key: "W",
            zone: LightZone::Backlight,
            brightness: lighting::slider(true, cx),
            speed: lighting::slider(false, cx),
            color,
            paint: BTreeMap::new(),
            editing_macro: None,
            macro_name,
            sequence,
            mode: MacroMode::NoStop,
            repetitions,
            renaming: None,
            slot_name,
        }
    }

    pub(super) fn online(&self) -> bool {
        self.snapshot.connection == Connection::Online && self.snapshot.data.is_some()
    }

    pub(super) fn subtitle(&self) -> &str {
        if self.online()
            && let Some(state) = &self.snapshot.data
        {
            return &self.snapshot.slot_names[usize::from(state.active_slot - 1)];
        }
        match self.snapshot.connection {
            Connection::Missing => "未检测到键盘",
            _ => "等待键盘响应",
        }
    }
}

impl Periph {
    pub(super) fn refresh_devices(&mut self, cx: &mut Context<Self>) {
        self.submit(Command::Refresh, cx);
        self.submit_keyboard(KeyboardCommand::Refresh, cx);
        self.gamepads.submit(0, GamepadCommand::Refresh, cx);
    }

    fn submit_keyboard(&mut self, command: KeyboardCommand, cx: &mut Context<Self>) {
        let keyboard = &mut self.keyboard;
        if keyboard.pending.is_some() || (!keyboard.online() && command != KeyboardCommand::Refresh) {
            return;
        }
        match keyboard.send.try_send((keyboard.snapshot.generation, command.clone())) {
            Ok(()) => keyboard.pending = Some(command),
            Err(_) => keyboard.snapshot.error = Some("键盘后台忙，请刷新后重试".into()),
        }
        cx.notify();
    }

    pub(super) fn disconnect_keyboard(&mut self, reason: String, window: &mut Window, cx: &mut Context<Self>) {
        self.keyboard.pending = None;
        self.sync_keyboard(
            KeyboardSnapshot {
                error: Some(reason),
                ..Default::default()
            },
            None,
            None,
            window,
            cx,
        );
    }

    pub(super) fn sync_keyboard(
        &mut self,
        next: KeyboardSnapshot,
        result: Option<Result<String, String>>,
        saved: Option<u8>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous = std::mem::replace(&mut self.keyboard.snapshot, next);
        let success = matches!(result, Some(Ok(_)));
        let command = result.as_ref().and_then(|_| self.keyboard.pending.take());
        let before = previous.data.as_ref();
        let after = self.keyboard.snapshot.data.as_ref();
        let changed = before.map(|s| s.active_slot) != after.map(|s| s.active_slot);
        let reset = changed || !self.keyboard.online();
        let trigger_changed = reset
            || before.map(|s| &s.actuation) != after.map(|s| &s.actuation)
            || (success
                && matches!(
                    command,
                    Some(KeyboardCommand::SetActuation(_) | KeyboardCommand::ResetActuation)
                ));
        let light_changed = reset
            || before.map(|s| &s.lighting) != after.map(|s| &s.lighting)
            || matches!(
                command,
                Some(KeyboardCommand::SetLight { .. } | KeyboardCommand::SetCustomKeyColors(_))
            );
        let macro_changed = reset
            || self.keyboard.editing_macro.is_some_and(|slot| {
                let index = usize::from(slot - 1);
                before.and_then(|s| s.macros.get(index)) != after.and_then(|s| s.macros.get(index))
                    || previous.macro_names[index] != self.keyboard.snapshot.macro_names[index]
            });
        let bindings_changed = reset || before.map(|s| (&s.base, &s.function)) != after.map(|s| (&s.base, &s.function));
        if reset || (success && matches!(command, Some(KeyboardCommand::RenameSlot { .. }))) {
            self.keyboard.renaming = None;
        }
        if self.device == Device::Keyboard && reset {
            nyui::close_dialog(window, cx);
        }
        if self.device == Device::Keyboard && bindings_changed {
            self.shortcut = None;
            if self.binding_focus.is_focused(window) {
                window.blur(cx);
            }
        }
        if macro_changed || (success && saved == self.keyboard.editing_macro && saved.is_some()) {
            if self.device == Device::Keyboard {
                self.stop_recording(window, cx);
            }
            self.keyboard.editing_macro = None;
        }
        if trigger_changed {
            self.keyboard.load_trigger(window, cx);
        }
        if light_changed {
            if reset || (success && matches!(command, Some(KeyboardCommand::SetCustomKeyColors(_)))) {
                self.keyboard.paint.clear();
            }
            self.keyboard.load_light(window, cx);
        }
        if let Some(result) = result
            && (self.device == Device::Keyboard || result.is_err())
        {
            let (tone, message) = match result {
                Ok(text) => (ToastKind::Success, text),
                Err(text) => (ToastKind::Error, text),
            };
            if !message.is_empty() {
                nyui::show_toast(window, cx, move || Toast::new("keyboard-result", tone, message.clone()));
            }
        }
        cx.notify();
    }

    fn confirm_keyboard(
        &self,
        title: &'static str,
        text: impl Into<SharedString>,
        command: KeyboardCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let generation = self.keyboard.snapshot.generation;
        let accept = cx.listener(move |ui, _, _, cx| {
            if ui.device == Device::Keyboard && ui.keyboard.snapshot.generation == generation {
                ui.submit_keyboard(command.clone(), cx);
            }
        });
        nyui::overlay::confirm("keyboard-edit", title, text, window, cx, accept);
    }

    pub(super) fn keyboard_content(
        &self,
        actions: &mut Option<AnyElement>,
        compact: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let keyboard = &self.keyboard;
        if keyboard.page == TEST_PAGE {
            return self.key_test_page(actions, compact, window, cx);
        }
        let Some(state) = keyboard.snapshot.data.as_ref().filter(|_| keyboard.online()) else {
            return column().mt(px(60.)).child(
                EmptyState::new(keyboard.subtitle())
                    .image(
                        self.device_photo(Device::Keyboard, true)
                            .size(px(180.))
                            .object_fit(ObjectFit::Contain),
                    )
                    .description(
                        keyboard
                            .snapshot
                            .error
                            .clone()
                            .unwrap_or_else(|| "请通过 USB 连接 ATK VELOTA NOTHING 68".into()),
                    )
                    .action(
                        Button::new("keyboard-reconnect")
                            .label("刷新")
                            .disabled(keyboard.pending.is_some())
                            .on_click(cx.listener(|ui, _, _, cx| ui.refresh_devices(cx))),
                    ),
            );
        };
        let page = match keyboard.page {
            0 => self.keyboard_overview(state, compact, window, cx),
            1 => self.keyboard_params(state.params, cx),
            2 => self.trigger_page(window, cx),
            3 => self.keyboard_mapping(state, window, cx),
            4 => self.keyboard_lighting(state, window, cx),
            5 => self.keyboard_macros(state, actions, cx),
            _ => self.keyboard_profiles(state, cx),
        };
        if let Some(command) = &keyboard.pending
            && RestartTarget::for_command(state, command).is_some()
        {
            *actions = Some(
                hint("正在应用设置，键盘可能会短暂断开…", cx)
                    .debug_selector(|| "atk-switch-pending".to_owned())
                    .into_any_element(),
            );
        }
        if let Some(error) = &keyboard.snapshot.error {
            column()
                .gap(CARD_GAP)
                .child(InlineNotice::new("keyboard-error", error.clone()))
                .child(page)
        } else {
            page
        }
    }
}
