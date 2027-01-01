mod buttons;
mod controls;
mod customize;
mod gamepad;
mod key_input;
mod key_tester;
mod keyboard;
mod lights;
mod macros;
mod navigation;
mod overview;
mod profiles;
mod programs;
mod theme;
mod trajectory;
mod widgets;

use std::sync::Arc;

use controls::*;
use device_core::gamepad::GamepadCommand;
use device_core::lighting::{Effect, Lighting, Zone};
use device_core::{Command, Connection, Setting, Snapshot};
use nyui::components::{InputEvent, Surface, *};
use nyui::gpui::assets::IconName;
use nyui::gpui::prelude::FluentBuilder;
use nyui::gpui::{self, *};
use nyui::theme::ThemeManager;
pub use theme::config;
use tokio::sync::mpsc;
use widgets::*;

use crate::{RequestKind, Update};

const BATTERY_TITLE: &str = "电池";
const CUSTOM_TITLE: &str = "自定义";
const PAGES: [&str; 10] = [
    "设备概览",
    "性能",
    "滚轮",
    "按键映射",
    "灯光",
    "宏",
    "配置文件",
    BATTERY_TITLE,
    "鼠标测试",
    CUSTOM_TITLE,
];
const TRAJECTORY_PAGE: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Device {
    Mouse,
    Keyboard,
    Gamepad(u64),
}

fn row() -> Div {
    div().flex().items_center()
}

fn column() -> Div {
    div().flex().flex_col()
}

fn hint(text: impl Into<SharedString>, cx: &App) -> Div {
    let theme = ThemeManager::current(cx);
    let style = theme.typography.caption;
    div()
        .text_size(style.size)
        .line_height(style.line_height)
        .text_color(theme.colors.text_muted)
        .child(text.into())
}

fn title(text: impl Into<SharedString>, cx: &App) -> Div {
    let style = ThemeManager::current(cx).typography.subtitle;
    div()
        .text_size(style.size)
        .line_height(style.line_height)
        .font_weight(style.weight)
        .child(text.into())
}

pub struct Periph {
    device:        Device,
    custom:        customize::Editor,
    closing:       bool,
    gamepads:      gamepad::Gamepads,
    keyboard:      keyboard::Keyboard,
    key_tester:    key_tester::KeyTester,
    key_input:     Option<key_input::KeyInput>,
    test_focus:    FocusHandle,
    trajectory:    trajectory::Trajectory,
    state:         Snapshot,
    page:          usize,
    connected:     bool,
    pending:       bool,
    message:       Result<String, String>,
    send:          mpsc::Sender<(u64, Command)>,
    mouse:         Arc<Image>,
    razer_logo:    Arc<Image>,
    thumbnail:     Arc<Image>,
    devices_open:  bool,
    fields:        Vec<NumberField>,
    edit_stage:    Option<usize>,
    linked:        bool,
    temporary_dpi: bool,
    lamp:          Zone,
    lamp_dirty:    bool,
    light_speed:   Entity<SliderState>,
    first_color:   Entity<InputState>,
    second_color:  Entity<InputState>,
    edit_button:   device_core::buttons::Button,
    shortcut:      Option<device_core::macros::Shortcut>,
    binding_focus: FocusHandle,
    key_modifiers: u8,
    clutch_dpi:    Entity<InputState>,
    editing_macro: Option<u32>,
    macro_name:    Entity<InputState>,
    sequence:      Entity<TextareaState>,
    mode:          device_core::macros::Playback,
    repetitions:   Entity<InputState>,
    capture_focus: FocusHandle,
    recording:     Option<macros::Recording>,
    profile_id:    Option<u32>,
    renaming:      Option<u32>,
    profile_name:  Entity<InputState>,
    programs:      programs::Programs,
}

impl Periph {
    pub fn new(
        send: mpsc::Sender<(u64, Command)>,
        updates: async_channel::Receiver<Update>,
        keyboard_send: mpsc::Sender<(u64, device_core::keyboard::KeyboardCommand)>,
        gamepad_send: mpsc::Sender<(u64, GamepadCommand)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        window.on_window_should_close(cx, Self::close_handler(cx));
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = updates.recv().await {
                if this
                    .update_in(cx, |ui, window, cx| {
                        match event {
                            Update::Quit => {
                                ui.leave_custom_page(window, cx);
                                crate::placement::save(window, cx);
                                cx.quit();
                                return;
                            },
                            Update::Keyboard(state) => ui.sync_keyboard(*state, None, None, window, cx),
                            Update::KeyboardResult(state, result, slot) => {
                                ui.sync_keyboard(*state, Some(result), slot, window, cx)
                            },
                            Update::KeyboardDisconnected(reason) => ui.disconnect_keyboard(reason, window, cx),
                            Update::Gamepads(state) => ui.sync_gamepads(state, None, window, cx),
                            Update::GamepadResult(state, result) => ui.sync_gamepads(state, Some(result), window, cx),
                            Update::Disconnected(reason) => {
                                ui.finish_programs(false, window, cx);
                                if ui.device == Device::Mouse {
                                    nyui::close_dialog(window, cx);
                                    ui.stop_recording(window, cx);
                                    ui.devices_open = false;
                                }
                                ui.connected = false;
                                ui.pending = false;
                                ui.state = Snapshot::default();
                                ui.message = Err(reason)
                            },
                            Update::State(state) => ui.sync(state, false, window, cx),
                            Update::Result(state, message, request) => {
                                ui.pending = false;
                                let saving_programs = ui.programs.saving.is_some();
                                ui.finish_programs(message.is_ok(), window, cx);
                                if message.is_ok()
                                    && let RequestKind::SaveMacro(id) = request
                                    && ui.editing_macro == Some(id)
                                {
                                    ui.editing_macro = None;
                                }
                                ui.sync(
                                    state,
                                    matches!(request, RequestKind::Refresh) || message.is_err(),
                                    window,
                                    cx,
                                );
                                if !ui.pending {
                                    if (saving_programs || ui.device == Device::Mouse && matches!(ui.page, 3 | 5 | 6))
                                        && let Err(error) = &message
                                    {
                                        let error = error.clone();
                                        nyui::show_toast(window, cx, move || {
                                            Toast::new("edit-error", ToastKind::Error, error.clone())
                                        });
                                    }
                                    if !saving_programs || message.is_err() {
                                        ui.message = message;
                                    }
                                }
                            },
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        let fields = Field::ALL.into_iter().map(|field| field.create(window, cx)).collect();
        let mut color =
            |v: &str, cx: &mut Context<Self>| cx.new(|cx| InputState::new(window, cx).default_value(v.to_owned()));
        let first_color = color("#35D6A0", cx);
        let second_color = color("#3870EB", cx);
        for input in [&first_color, &second_color] {
            cx.subscribe(input, |ui, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    ui.apply_lighting(cx)
                }
            })
            .detach();
        }
        let profile_name = cx.new(|cx| InputState::new(window, cx).placeholder("配置名称"));
        cx.subscribe(&profile_name, |ui, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                ui.rename_profile(cx);
            } else if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        let macro_name = cx.new(|cx| InputState::new(window, cx).placeholder("输入宏名称"));
        let repetitions = cx.new(|cx| InputState::new(window, cx).placeholder("2～255").default_value("3"));
        for field in [&macro_name, &repetitions] {
            cx.subscribe(field, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })
            .detach();
        }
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
        let binding_focus = cx.focus_handle();
        cx.on_blur(&binding_focus, window, |ui, _, cx| {
            ui.key_modifiers = 0;
            cx.notify();
        })
        .detach();
        let capture_focus = cx.focus_handle();
        cx.on_blur(&capture_focus, window, |ui, window, cx| ui.stop_recording(window, cx))
            .detach();
        cx.bind_keys(["tab", "shift-tab"].map(|key| KeyBinding::new(key, NoAction, Some("KeyboardTest"))));
        cx.observe_window_activation(window, |ui, window, cx| {
            if matches!(ui.device, Device::Gamepad(_)) {
                ui.gamepads.monitor(window.is_window_active(), cx);
            }
            if !window.is_window_active() {
                ui.key_tester.interrupt();
                ui.trajectory.interrupt();
                if ui.binding_focus.is_focused(window) {
                    window.blur(cx);
                }
                ui.stop_recording(window, cx);
            }
            cx.notify();
        })
        .detach();
        Self {
            device: Device::Mouse,
            custom: customize::Editor::new(),
            closing: false,
            gamepads: gamepad::Gamepads::new(gamepad_send),
            keyboard: keyboard::Keyboard::new(keyboard_send, window, cx),
            key_tester: Default::default(),
            key_input: None,
            test_focus: cx.focus_handle(),
            trajectory: Default::default(),
            state: Snapshot::default(),
            page: 0,
            connected: false,
            pending: false,
            message: Ok(String::new()),
            send,
            devices_open: false,
            thumbnail: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../../assets/phantom-w-500.png").to_vec(),
            )),
            razer_logo: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../../assets/razer-wordmark.png").to_vec(),
            )),
            mouse: Arc::new(Image::from_bytes(
                ImageFormat::Jpeg,
                include_bytes!("../../assets/phantom-w-4.jpg").to_vec(),
            )),
            fields,
            edit_stage: None,
            linked: true,
            temporary_dpi: false,
            lamp: Zone::default(),
            lamp_dirty: false,
            light_speed: Self::light_speed(cx),
            first_color,
            second_color,
            edit_button: device_core::buttons::Button::Clutch,
            shortcut: None,
            binding_focus,
            key_modifiers: 0,
            clutch_dpi: cx.new(|cx| InputState::new(window, cx).default_value("400")),
            editing_macro: None,
            macro_name,
            sequence,
            mode: Default::default(),
            repetitions,
            capture_focus,
            recording: None,
            profile_id: None,
            renaming: None,
            profile_name,
            programs: programs::Programs::new(window, cx),
        }
    }

    fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.closing = true;
        self.flush_custom_name(window, cx);
        self.ready_to_close()
    }

    fn ready_to_close(&self) -> bool {
        self.closing && self.custom.ready_to_close() && self.programs.saving.is_none()
    }

    fn finish_close(&self, window: &mut Window) {
        if self.ready_to_close() {
            window.remove_window();
        }
    }

    fn sync(&mut self, state: Snapshot, reconcile: bool, window: &mut Window, cx: &mut Context<Self>) {
        let reset = !self.connected || state.generation != self.state.generation;
        if reset {
            self.pending = self.programs.saving.is_some();
            self.message = Ok("".into());
            self.temporary_dpi = false;
        }
        self.connected = true;
        let prev = std::mem::replace(&mut self.state, state);
        let library = &self.state.library;
        let library_changed = reset || prev.library.revision != library.revision;
        let current = self.state.current_profile;
        let switched =
            current != prev.current_profile || (library.manual != prev.library.manual && current == library.manual);
        if library_changed || switched {
            if self.device == Device::Mouse && (library_changed || self.page == 6) {
                nyui::close_dialog(window, cx);
            }
            if let Some(id) = self.renaming
                && library.profile(id).is_err()
            {
                self.renaming = None;
            }
            let editing = self.programs.has_draft(cx) || self.programs.saving.is_some();
            let profile = if !editing && !reset && library.profiles.len() > prev.library.profiles.len() {
                library.profiles.last().map(|p| p.id)
            } else if switched && current.is_some() && self.renaming.is_none() && !editing {
                current
            } else {
                self.profile_id
                    .filter(|&id| library.profile(id).is_ok())
                    .or(current)
                    .or(library.manual)
            };
            if profile != self.profile_id {
                self.load_profile(profile, window, cx);
            } else if library_changed {
                if let Some(id) = profile
                    && prev.library.profile(id).ok().map(|p| &p.programs)
                        != library.profile(id).ok().map(|p| &p.programs)
                {
                    self.programs.reset_rule_selection();
                }
                self.match_programs();
            }
        }
        if library_changed
            && let Some(id) = self.editing_macro
            && id != 0
            && self.state.library.macro_by_id(id).is_err()
        {
            if self.device == Device::Mouse {
                self.stop_recording(window, cx);
            }
            self.editing_macro = None;
        }
        let v = &self.state.values;
        let profile_changed = reset || switched || self.state.board.active != prev.board.active;
        if profile_changed && self.device == Device::Mouse {
            self.shortcut = None;
            if self.binding_focus.is_focused(window) {
                window.blur(cx);
            }
        }
        let lights_off = v.brightness == Some(0) && prev.values.brightness != v.brightness;
        let stages_changed = v.stages != prev.values.stages
            || self.state.preferences.disabled_stages != prev.preferences.disabled_stages;
        if profile_changed || (stages_changed && self.page != 1) {
            self.edit_stage = None;
        }
        if profile_changed || stages_changed || reconcile || v.dpi != prev.values.dpi {
            self.load_dpi(window, cx);
        }
        for field in Field::ALL {
            if let Some(value) = field.get(&self.state)
                && (reset || reconcile || field.get(&prev) != Some(value))
            {
                self.set_number(field, value, window, cx);
            }
        }
        if profile_changed || reconcile || lights_off {
            self.lamp_dirty = false;
            self.load_lighting(window, cx);
        } else if self.lamp_dirty {
            self.apply_lighting(cx);
        } else if prev.lighting != self.state.lighting {
            self.load_lighting(window, cx);
        }
    }

    fn submit(&mut self, command: Command, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        if self.send.try_send((self.state.generation, command)).is_ok() {
            self.pending = true;
            self.message = Ok(String::new());
        } else {
            self.message = Err("后台忙，请重试".into())
        }
        cx.notify()
    }

    fn navigate(&mut self, page: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate_to(&(self.device, page), window, cx);
    }

    fn navigate_to(&mut self, &(device, page): &(Device, usize), window: &mut Window, cx: &mut Context<Self>) {
        if self.customizing() && (device != self.device || page != self.pages().1) {
            self.leave_custom_page(window, cx);
        }
        let page = match device {
            Device::Gamepad(id) if !self.gamepads.has_page(id, page) => 0,
            _ => page,
        };
        self.stop_recording(window, cx);
        nyui::close_dialog(window, cx);
        self.devices_open = false;
        let key_test = device == Device::Keyboard && page == keyboard::TEST_PAGE;
        if !key_test {
            self.key_input = None;
            self.key_tester.interrupt();
        } else if self.key_input.is_none() {
            self.key_input = key_input::KeyInput::start(window, cx);
        }
        let mouse_test = device == Device::Mouse && page == TRAJECTORY_PAGE;
        if !mouse_test && self.device == Device::Mouse && self.page == TRAJECTORY_PAGE {
            self.trajectory.interrupt();
            if window.is_fullscreen() {
                window.toggle_fullscreen();
            }
        }
        if key_test || mouse_test {
            window.focus(&self.test_focus, cx);
        } else if self.test_focus.is_focused(window) {
            window.blur(cx);
        }
        let was_gamepad = matches!(self.device, Device::Gamepad(_));
        let gamepad = matches!(device, Device::Gamepad(_));
        let gamepad_page_changed = gamepad && self.gamepads.page != page;
        if self.device != device || gamepad_page_changed {
            self.shortcut = None;
            self.device = device;
        }
        match device {
            Device::Mouse => self.page = page,
            Device::Keyboard => self.keyboard.page = page,
            Device::Gamepad(_) => self.gamepads.page = page,
        }
        if gamepad != was_gamepad || gamepad_page_changed {
            self.gamepads.monitor(gamepad && window.is_window_active(), cx);
        }
        self.refresh_running(cx);
        cx.notify();
    }

    fn pages(&self) -> (&'static [&'static str], usize) {
        match self.device {
            Device::Keyboard => (&keyboard::PAGES, self.keyboard.page),
            Device::Mouse => (&PAGES, self.page),
            Device::Gamepad(_) => (&gamepad::PAGES, self.gamepads.page),
        }
    }

    fn customizing(&self) -> bool {
        let (pages, current) = self.pages();
        pages[current] == CUSTOM_TITLE
    }

    fn status(&self) -> &'static str {
        if !self.connected {
            return "等待后台连接";
        }
        match self.state.connection {
            Connection::Online if self.state.idle => "闲置 · 等待唤醒",
            Connection::Online => "已连接",
            Connection::Missing => "未检测到接收器",
            Connection::Unresponsive => "等待鼠标响应",
        }
    }
}

struct BatteryView {
    level:   Option<u8>,
    status:  &'static str,
    updated: Option<u64>,
    label:   String,
}

impl BatteryView {
    fn mouse(values: &device_core::Readings) -> Self {
        Self {
            level:   values.battery,
            status:  match values.charging {
                Some(true) => "充电中",
                Some(false) => "未充电",
                None => "充电状态未知",
            },
            updated: values.updated,
            label:   values.battery.map_or_else(|| "—".into(), |level| format!("{level}%")),
        }
    }

    fn gamepad(pad: &device_core::gamepad::Gamepad) -> Option<Self> {
        let (battery, label, status) = pad.battery_display()?;
        Some(Self {
            level: Some(battery.level),
            status,
            updated: Some(battery.updated),
            label,
        })
    }

    fn section(&self, cx: &App) -> Section {
        section("电量")
            .when_some(self.updated, |card, stamp| {
                card.action(hint(format!("更新于 {}", local_time(stamp)), cx))
            })
            .child(self.meter(cx))
    }

    fn shortcut(&self, page: usize, cx: &Context<Periph>) -> AnyElement {
        let theme = ThemeManager::current(cx);
        gpui::base::Button::new("go-power")
            .accessibility_label(format!("电量 {}，{}，查看{BATTERY_TITLE}", self.label, self.status))
            .debug_selector(|| "go-power".to_string())
            .flex()
            .flex_col()
            .items_start()
            .w_full()
            .max_w(px(280.))
            .cursor_pointer()
            .rounded(px(8.))
            .focus_visible(|el| el.shadow(theme.metrics.focus_ring(theme.colors.focus)))
            .on_click(cx.listener(move |ui, _, window, cx| ui.navigate(page, window, cx)))
            .child(self.meter(cx))
            .into_any_element()
    }

    fn meter(&self, cx: &App) -> Div {
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let level = self.level.unwrap_or_default().min(100);
        let battery = f32::from(level);
        column()
            .w_full()
            .gap(px(10.))
            .child(
                row()
                    .gap(px(9.))
                    .child(Self::icon(level, px(24.), c.success))
                    .child(
                        div()
                            .font_family(theme.typography.mono_family.clone())
                            .text_size(px(18.))
                            .line_height(px(27.))
                            .font_weight(FontWeight::BOLD)
                            .child(self.label.clone()),
                    )
                    .child(div().text_color(c.on_inverse_muted).child(self.status)),
            )
            .child(
                gpui::base::Progress::new("battery")
                    .debug_selector(|| "battery".to_owned())
                    .accessibility_label("电量")
                    .value(battery)
                    .w_full()
                    .h(px(5.))
                    .rounded_full()
                    .bg(rgb(0x232327))
                    .child(div().w(relative(battery / 100.)).h_full().rounded_full().bg(c.success)),
            )
    }

    fn icon(level: u8, width: Pixels, color: Hsla) -> Canvas<()> {
        let level = f32::from(level.min(100)) / 100.;
        let unit = width / 22.;
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let pixel = px(1.) / window.scale_factor() / unit;
                let rect = |x: f32, y: f32, w: f32, h: f32| {
                    Bounds::new(bounds.origin + point(unit * x, unit * y), size(unit * w, unit * h))
                };
                window.paint_quad(
                    outline(rect(0.1, 0.35, 18.8, 11.3), color, BorderStyle::default())
                        .border_widths(unit * 1.3)
                        .corner_radii(unit * 2.85),
                );
                if level > 0. {
                    window.paint_quad(fill(rect(2.6, 2.8, (13.8 * level).max(pixel), 6.4), color).corner_radii(unit));
                }
                let terminal = rect(18.9 + pixel.max(0.6), 4., 1.8, 4.);
                window.paint_quad(fill(terminal, color).corner_radii(unit * 0.8));
            },
        )
        .flex_shrink_0()
        .w(width)
        .h(unit * 12.)
    }
}

impl Render for Periph {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ThemeManager::current(cx);
        let colors = theme.colors;
        let ty = &theme.typography;
        let online = self.state.connection == Connection::Online;
        let available = online || (self.connected && matches!(self.page, 5 | 6));
        let compact = window.viewport_size().width < px(980.);
        let mouse_test = self.device == Device::Mouse && self.page == TRAJECTORY_PAGE;
        let fullscreen = mouse_test && window.is_fullscreen();
        let mut actions = None;
        let content = if self.customizing() {
            self.customize_page(compact, window, cx)
        } else if let Device::Gamepad(id) = self.device {
            self.gamepad_page(id, compact, window, cx)
        } else if self.device == Device::Keyboard {
            self.keyboard_content(&mut actions, compact, window, cx)
        } else if mouse_test {
            self.trajectory_page(&mut actions, window, cx)
        } else if !available {
            column().mt(px(60.)).child(
                EmptyState::new(self.status())
                    .image(
                        self.device_photo(Device::Mouse, true)
                            .size(px(152.))
                            .object_fit(ObjectFit::Contain),
                    )
                    .description(
                        if !self.connected {
                            self.message
                                .as_ref()
                                .err()
                                .cloned()
                                .unwrap_or_else(|| "可点击刷新重新连接".into())
                        } else if self.state.connection == Connection::Missing {
                            "请插入鼠标的 HyperSpeed 2.4 GHz 接收器".into()
                        } else {
                            "接收器已插入，请移动鼠标唤醒设备".into()
                        },
                    )
                    .action(
                        Button::new("reconnect")
                            .label("刷新")
                            .disabled(self.pending)
                            .on_click(cx.listener(|ui, _, _, cx| ui.refresh_devices(cx))),
                    ),
            )
        } else {
            match self.page {
                0 => self.overview(compact, window, cx),
                1 => self.performance(cx),
                2 => self.scroll(window, cx),
                3 => self.buttons(window, cx),
                4 => self.lights(compact, window, cx),
                5 => {
                    let (toolbar, content) = self.macros(compact, cx);
                    actions = Some(toolbar.into_any_element());
                    content
                },
                6 => {
                    actions = Some(self.profile_actions(cx).into_any_element());
                    self.profiles(compact, cx)
                },
                _ => self.power(cx),
            }
        };
        let notice = self.message.as_ref().ok().filter(|text| {
            self.device == Device::Mouse
                && !self.customizing()
                && !text.is_empty()
                && self.connected
                && !self.pending
                && self.state.library_error.is_none()
                && self.state.error.is_none()
        });
        let (section_id, page, available) = match self.device {
            Device::Mouse => ("content", self.page, available),
            Device::Keyboard => ("keyboard-content", self.keyboard.page, self.keyboard.online()),
            Device::Gamepad(_) => ("gamepad-content", self.gamepads.page, true),
        };
        let key_test = self.device == Device::Keyboard && page == keyboard::TEST_PAGE;
        let main = column()
            .w_full()
            .min_w_0()
            .when(key_test || (page == 5 && available), |el| el.min_h_full())
            .px(navigation::page_inset(compact))
            .pb(px(if mouse_test { 14. } else { 32. }))
            .child(content);
        let main = if mouse_test {
            main.flex_1().min_h_0().into_any_element()
        } else {
            ScrollArea::new((section_id, page))
                .flex_1()
                .child(main)
                .into_any_element()
        };
        let view = cx.weak_entity();
        row()
            .relative()
            .size_full()
            .bg(colors.canvas)
            .font_family(ty.family.clone())
            .text_size(px(13.))
            .line_height(px(19.5))
            .text_color(colors.text)
            .when(mouse_test, |el| {
                el.capture_key_down(cx.listener(Self::trajectory_shortcut))
            })
            .when(key_test && !self.devices_open, |el| {
                el.key_context("KeyboardTest").capture_key_down(|event, window, cx| {
                    if matches!(event.keystroke.key.as_str(), "space" | "enter" | "tab")
                        && !event.keystroke.modifiers.alt
                        && !event.keystroke.modifiers.platform
                    {
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                })
            })
            .child(
                MouseNavigation::new("page-history", (self.device, page), cx.listener(Self::navigate_to)).available(
                    move |&(device, _), cx| match device {
                        Device::Gamepad(id) => view.upgrade().is_some_and(|v| v.read(cx).gamepads.get(id).is_some()),
                        _ => true,
                    },
                ),
            )
            .when(
                self.devices_open || self.recording.is_some() || self.binding_focus.is_focused(window),
                |el| {
                    el.child(on_mouse_navigation(cx.listener(|ui, &direction, _, cx| {
                        if ui.devices_open && direction == NavigationDirection::Back {
                            ui.devices_open = false;
                            cx.notify();
                        }
                    })))
                },
            )
            .when(!fullscreen, |el| el.child(self.navigation(compact, cx)))
            .child(
                column()
                    .min_w_0()
                    .flex_1()
                    .h_full()
                    .child(self.page_header(actions, compact, fullscreen, cx))
                    .child(main),
            )
            .when(!fullscreen, |el| el.child(Self::titlebar(cx)))
            .when_some(notice, |el, message| {
                let view = cx.weak_entity();
                let text = message.clone();
                el.child(
                    div().absolute().right(px(22.)).bottom(px(20.)).child(
                        Toast::new("result", ToastKind::Success, text.clone())
                            .duration(Some(std::time::Duration::from_millis(2200)))
                            .on_dismiss(move |_, cx| {
                                let _ = view.update(cx, |ui, cx| {
                                    if matches!(&ui.message, Ok(msg) if msg == &text) {
                                        ui.message = Ok(String::new());
                                        cx.notify();
                                    }
                                });
                            }),
                    ),
                )
            })
    }
}

fn local_time(stamp: u64) -> String {
    jiff::Timestamp::from_second(stamp as i64)
        .map(|t| {
            t.to_zoned_datetime(jiff::tz::TimeZone::system())
                .strftime("%T")
                .to_string()
        })
        .unwrap_or_else(|_| "—".into())
}

#[cfg(test)]
#[path = "../tests/desktop/mod.rs"]
mod tests;
