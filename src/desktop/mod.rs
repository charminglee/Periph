mod buttons;
mod controls;
mod lights;
mod macros;
mod profiles;
use crate::Update;
use controls::*;
use device_core::{
    Command, Connection, Setting, Snapshot,
    lighting::{Effect, Lighting, Zone},
    profiles::parse_programs,
};
use gpui_kit::{
    component::{
        Disableable, Icon, IconName, Sizable,
        button::*,
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
        scroll::ScrollableElement,
        slider::*,
        switch::Switch,
    },
    prelude::FluentBuilder,
    *,
};
use std::sync::Arc;
use tokio::sync::mpsc;

pub const ACCENT: u32 = 0x087c68;
const INK: u32 = 0x182c31;
const MUTED: u32 = 0x596e73;
const LINE: u32 = 0xdfe7e8;
const TINT: u32 = 0xe2f4ee;
const CANVAS: u32 = 0xf5f8f8;
const WHITE: u32 = 0xffffff;
const ERROR: u32 = 0xa23c27;
const PAGES: [&str; 8] = [
    "设备概览",
    "性能",
    "滚轮",
    "灯光",
    "电源",
    "按键映射",
    "宏",
    "配置文件",
];

fn row() -> Div {
    div().flex().items_center()
}
fn column() -> Div {
    div().flex().flex_col()
}
fn hint(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(13.))
        .text_color(rgb(MUTED))
        .child(text.into())
}
fn title(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(17.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}
fn group() -> Div {
    column()
        .bg(rgb(WHITE))
        .border_1()
        .border_color(rgb(LINE))
        .rounded(px(12.))
        .px_5()
        .py_4()
        .gap_4()
}
fn rule() -> Div {
    div().h_px().w_full().bg(rgb(LINE))
}
fn label(name: &'static str, note: impl Into<SharedString>) -> Div {
    column()
        .gap_1()
        .child(div().font_weight(FontWeight::MEDIUM).child(name))
        .child(hint(note))
}
fn pair(name: &'static str, note: impl Into<SharedString>, element: impl IntoElement) -> Div {
    row()
        .justify_between()
        .gap_4()
        .child(label(name, note))
        .child(element)
}
fn option(id: impl Into<ElementId>, name: impl Into<SharedString>, selected: bool) -> Button {
    let b = Button::new(id).label(name);
    if selected { b.primary() } else { b }
}

pub struct Center {
    state: Snapshot,
    page: usize,
    connected: bool,
    pending: bool,
    message: Result<String, String>,
    send: mpsc::Sender<(u64, Command)>,
    mouse: Arc<Image>,
    icon: Arc<Image>,
    fields: Vec<Number>,
    linked: bool,
    edit_stage: Option<usize>,
    selected: u16,
    multiple: bool,
    lamp: Zone,
    effect_edited: bool,
    level_edited: bool,
    first_color: Entity<InputState>,
    second_color: Entity<InputState>,
    edit_button: device_core::buttons::Button,
    keyboard: Entity<InputState>,
    clutch_dpi: Entity<InputState>,
    macro_id: u32,
    macro_name: Entity<InputState>,
    sequence: Entity<TextareaState>,
    mode: device_core::macros::Playback,
    repetitions: Entity<InputState>,
    capture_focus: FocusHandle,
    recording: Option<macros::Recording>,
    profile_id: Option<u32>,
    profile_name: Entity<InputState>,
    programs: Entity<TextareaState>,
    confirm: Option<(String, device_core::profiles::Edit)>,
}

impl Center {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (send, updates) = crate::background();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = updates.recv().await {
                if this
                    .update_in(cx, |ui, window, cx| {
                        match event {
                            Update::Quit => {
                                crate::placement::save(window, cx);
                                cx.quit();
                                return;
                            }
                            Update::Disconnected(reason) => {
                                ui.connected = false;
                                ui.pending = false;
                                ui.state = Snapshot::default();
                                ui.message = Err(reason)
                            }
                            Update::State(state) => ui.sync(state, false, window, cx),
                            Update::Result(state, message, refresh) => {
                                ui.pending = false;
                                ui.sync(state, refresh || message.is_err(), window, cx);
                                ui.message = message;
                            }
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

        let fields = Field::ALL
            .into_iter()
            .map(|field| Number::new(field, window, cx))
            .collect();
        let mut color = |v: &str, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).default_value(v.to_owned()))
        };
        let first_color = color("35D6A0", cx);
        let second_color = color("3870EB", cx);
        for input in [&first_color, &second_color] {
            cx.subscribe(input, |ui, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    ui.effect_edited = true;
                    cx.notify()
                }
            })
            .detach();
        }
        let capture_focus = cx.focus_handle();
        cx.on_blur(&capture_focus, window, |ui, window, cx| {
            ui.stop_recording(window, cx)
        })
        .detach();
        cx.observe_window_activation(window, |ui, window, cx| {
            if !window.is_window_active() {
                ui.stop_recording(window, cx)
            }
        })
        .detach();
        Self {
            state: Snapshot::default(),
            page: 0,
            connected: false,
            pending: false,
            message: Ok("正在连接后台…".into()),
            send,
            icon: Arc::new(Image::from_bytes(
                ImageFormat::Svg,
                include_bytes!("../../assets/center.svg").to_vec(),
            )),
            mouse: Arc::new(Image::from_bytes(
                ImageFormat::Svg,
                include_bytes!("../../assets/basilisk.svg").to_vec(),
            )),
            fields,
            linked: true,
            edit_stage: None,
            selected: 4095,
            multiple: false,
            lamp: Zone::default(),
            effect_edited: false,
            level_edited: false,
            first_color,
            second_color,
            edit_button: device_core::buttons::Button::Back,
            keyboard: cx.new(|cx| InputState::new(window, cx).placeholder("Ctrl+C")),
            clutch_dpi: cx.new(|cx| InputState::new(window, cx).default_value("400")),
            macro_id: 0,
            macro_name: cx.new(|cx| InputState::new(window, cx).placeholder("宏名称")),
            sequence: cx.new(|cx| {
                TextareaState::new(window, cx)
                    .rows(4)
                    .placeholder("Ctrl+C 150ms Ctrl+V")
            }),
            mode: Default::default(),
            repetitions: cx.new(|cx| InputState::new(window, cx).default_value("3")),
            capture_focus,
            recording: None,
            profile_id: None,
            profile_name: cx.new(|cx| InputState::new(window, cx).placeholder("配置名称")),
            programs: cx.new(|cx| {
                TextareaState::new(window, cx)
                    .rows(2)
                    .placeholder("每行一个 .exe 文件名、完整路径或 re: 正则表达式")
            }),
            confirm: None,
        }
    }

    fn sync(
        &mut self,
        state: Snapshot,
        reconcile: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let reset = !self.connected || state.generation != self.state.generation;
        if reset {
            self.pending = false;
            self.message = Ok("".into());
            self.edit_stage = None;
            self.selected = 4095;
        }
        self.connected = true;
        let prev = std::mem::replace(&mut self.state, state);
        let library = &self.state.library;
        let library_changed = reset || prev.library.revision != library.revision;
        let current = self.state.current_profile;
        let switched = current != prev.current_profile
            || (library.manual != prev.library.manual && current == library.manual);
        if library_changed || switched {
            if library_changed || self.page == 7 {
                self.confirm = None;
            }
            let profile = if !reset && library.profiles.len() > prev.library.profiles.len() {
                library.profiles.last().map(|p| p.id)
            } else if switched
                && current.is_some()
                && let Some(id) = self.profile_id
                && let Ok(p) = prev.library.profile(id)
                && self.profile_name.read(cx).value().trim() == p.name
                && parse_programs(&self.programs.read(cx).value())
                    .is_ok_and(|entries| entries == p.programs)
            {
                current
            } else {
                self.profile_id
                    .filter(|&id| library.profile(id).is_ok())
                    .or(current)
                    .or(library.manual)
            };
            if profile != self.profile_id {
                self.load_profile(profile, window, cx);
            }
        }
        if library_changed {
            let library = &self.state.library;
            if !reset
                && library.macros.len() > prev.library.macros.len()
                && self.macro_id == 0
                && let Some(m) = library.macros.last()
            {
                self.load_macro(m.id, window, cx);
            } else if self.macro_id != 0 && library.macro_by_id(self.macro_id).is_err() {
                self.load_macro(0, window, cx);
            }
        }
        let v = &self.state.values;
        if v.stages.as_ref().map(|s| s.active) != prev.values.stages.as_ref().map(|s| s.active) {
            self.edit_stage = None;
        }
        if reset
            || reconcile
            || (v.dpi != prev.values.dpi && self.edit_stage.is_none())
            || v.stages != prev.values.stages
        {
            if self
                .edit_stage
                .is_some_and(|i| v.stages.as_ref().is_none_or(|s| i >= s.values.len()))
            {
                self.edit_stage = None
            }
            self.load_dpi(window, cx);
        }
        for field in Field::ALL {
            if let Some(value) = field.get(&self.state)
                && (reset || reconcile || field.get(&prev) != Some(value))
            {
                self.fields[field as usize].set(value, window, cx);
            }
        }
        if reset || reconcile || prev.lighting != self.state.lighting {
            let zone = self
                .state
                .lighting
                .as_ref()
                .map(|l| l.zones[self.selected.trailing_zeros() as usize])
                .unwrap_or_default();
            self.load_zone(zone, window, cx)
        }
    }

    fn submit(&mut self, command: Command, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        if self.send.try_send((self.state.generation, command)).is_ok() {
            self.pending = true;
            self.message = Ok("正在应用…".into());
        } else {
            self.message = Err("后台忙，请重试".into())
        }
        cx.notify()
    }

    fn navigation(&self, cx: &mut Context<Self>) -> Div {
        let mut menu = column()
            .w(px(186.))
            .h_full()
            .flex_shrink_0()
            .px_3()
            .py_5()
            .gap_1()
            .bg(rgb(WHITE))
            .border_r_1()
            .border_color(rgb(LINE))
            .child(
                row()
                    .gap_3()
                    .pl_2()
                    .mb_6()
                    .child(img(self.icon.clone()).size(px(36.)))
                    .child(title("外设中心")),
            );
        for (i, icon) in [
            IconName::LayoutDashboard,
            IconName::Settings2,
            IconName::ChevronsUpDown,
            IconName::Palette,
            IconName::BatteryMedium,
            IconName::SquareTerminal,
            IconName::Play,
            IconName::Folder,
        ]
        .into_iter()
        .enumerate()
        {
            let active = i == self.page;
            menu = menu.child(
                Button::new(("page", i))
                    .ghost()
                    .justify_start()
                    .gap_3()
                    .w_full()
                    .h(px(42.))
                    .px_4()
                    .accessibility_label(PAGES[i])
                    .child(
                        row()
                            .w(px(122.))
                            .gap_3()
                            .child(Icon::new(icon).size(px(17.)))
                            .child(PAGES[i]),
                    )
                    .when(active, |b| b.bg(rgb(TINT)).text_color(rgb(ACCENT)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.stop_recording(window, cx);
                        this.confirm = None;
                        this.page = i;
                        cx.notify()
                    })),
            );
        }
        menu.child(div().flex_1())
            .child(hint("关闭窗口后驻留托盘").pl_2().mb_2())
            .child(rule())
            .child(
                row()
                    .justify_between()
                    .p_2()
                    .mt_1()
                    .child(hint("登录时启动"))
                    .child(
                        Switch::new("auto")
                            .accessibility_label("登录时启动")
                            .small()
                            .checked(self.state.autostart)
                            .disabled(!self.connected || self.pending)
                            .on_click(cx.listener(|ui, on: &bool, _, cx| {
                                ui.submit(Command::Autostart(*on), cx)
                            })),
                    ),
            )
    }

    fn overview(&self, cx: &mut Context<Self>) -> Div {
        let v = &self.state.values;
        let percent = v.battery.map_or("—".into(), |p| format!("{p}%"));
        let charging = match v.charging {
            Some(true) => "充电中",
            Some(false) => "未充电",
            None => "充电状态未知",
        };
        let hero = row()
            .bg(rgb(0xe6f2ef))
            .rounded(px(14.))
            .overflow_hidden()
            .px_8()
            .justify_between()
            .gap_3()
            .child(
                column()
                    .gap_2()
                    .child(
                        div()
                            .text_color(rgb(ACCENT))
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("RAZER   /   幻影白"),
                    )
                    .child(
                        div()
                            .text_size(px(28.))
                            .font_weight(FontWeight::BOLD)
                            .child(self.state.model.clone()),
                    )
                    .child(hint("HyperSpeed   ·   2.4 GHz"))
                    .child(
                        row()
                            .mt_5()
                            .gap_2()
                            .child(
                                Icon::new(if v.charging == Some(true) {
                                    IconName::BatteryCharging
                                } else {
                                    IconName::BatteryMedium
                                })
                                .size(px(23.))
                                .text_color(rgb(ACCENT)),
                            )
                            .child(title(percent))
                            .child(hint(charging)),
                    )
                    .child(
                        div()
                            .w(px(208.))
                            .h(px(6.))
                            .rounded_full()
                            .bg(rgb(0xc9dfd9))
                            .child(
                                div()
                                    .rounded_full()
                                    .h_full()
                                    .w(relative(v.battery.unwrap_or(0) as f32 / 100.))
                                    .bg(rgb(ACCENT)),
                            ),
                    ),
            )
            .child(img(self.mouse.clone()).w(px(192.)).h(px(269.)).mr_6());
        let mut rows = group().child(title("当前设置"));
        let mode = if v.smart == Some(true) {
            "智能滚动"
        } else if v.free_spin == Some(true) {
            "自由滚动"
        } else if v.free_spin == Some(false) {
            "触觉滚动"
        } else {
            "—"
        };
        for (i, (name, value, page)) in [
            (
                "灵敏度",
                v.dpi.map_or("—".into(), |d| format!("{d} DPI")),
                1,
            ),
            (
                "轮询率",
                v.polling.map_or("—".into(), |r| format!("{r} Hz")),
                1,
            ),
            ("滚轮模式", mode.into(), 2),
            (
                "灯光亮度",
                v.brightness.map_or("—".into(), |b| format!("{b}%")),
                3,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            rows = rows.child(
                row().justify_between().child(name).child(
                    Button::new(("go", i))
                        .ghost()
                        .label(value)
                        .child(Icon::new(IconName::ChevronRight).small())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.page = page;
                            cx.notify()
                        })),
                ),
            );
        }
        column().gap_4().child(hero).child(rows)
    }
}

impl Render for Center {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let online = self.state.connection == Connection::Online;
        let status = if !self.connected {
            "等待后台连接"
        } else {
            match self.state.connection {
                Connection::Online if self.state.idle => "闲置 · 等待唤醒",
                Connection::Online => "已连接",
                Connection::Missing => "未检测到接收器",
                Connection::Unresponsive => "等待鼠标响应",
            }
        };
        let head = row()
            .justify_between()
            .child(
                div()
                    .text_size(px(23.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(PAGES[self.page]),
            )
            .child(
                row()
                    .gap_3()
                    .child(div().size(px(8.)).rounded_full().bg(rgb(if online {
                        ACCENT
                    } else {
                        MUTED
                    })))
                    .child(hint(status))
                    .child(
                        Button::new("refresh")
                            .ghost()
                            .icon(IconName::RefreshCw)
                            .label("刷新")
                            .disabled(self.pending)
                            .on_click(
                                cx.listener(|this, _, _, cx| this.submit(Command::Refresh, cx)),
                            ),
                    ),
            );
        let content = if !online && !(self.connected && self.page >= 6) {
            column()
                .gap_4()
                .items_center()
                .mt_12()
                .child(img(self.mouse.clone()).w(px(140.)).h(px(196.)))
                .child(title(status))
                .child(hint(if !self.connected {
                    "可点击刷新重新连接"
                } else if self.state.connection == Connection::Missing {
                    "请插入鼠标的 HyperSpeed 2.4 GHz 接收器"
                } else {
                    "接收器已插入，请移动鼠标唤醒设备"
                }))
        } else {
            match self.page {
                0 => self.overview(cx),
                1 => self.performance(cx),
                2 => self.scroll(cx),
                3 => self.lights(cx),
                4 => self.power(cx),
                5 => self.buttons(cx),
                6 => self.macros(cx),
                _ => self.profiles(cx),
            }
        };
        let content = if let Some((label, edit)) = &self.confirm {
            let edit = edit.clone();
            column().gap_4().child(
                group().child(title("确认操作")).child(label.clone()).child(
                    row()
                        .gap_2()
                        .child(Button::new("confirm").primary().label("确认").on_click(
                            cx.listener(move |ui, _, _, cx| {
                                ui.confirm = None;
                                ui.edit(edit.clone(), cx)
                            }),
                        ))
                        .child(Button::new("cancel").label("取消").on_click(cx.listener(
                            |ui, _, _, cx| {
                                ui.confirm = None;
                                cx.notify()
                            },
                        ))),
                ),
            )
        } else {
            content
        };
        let (message, color) = match (
            &self.message,
            self.state
                .library_error
                .as_ref()
                .or(self.state.error.as_ref()),
        ) {
            _ if self.page < 5
                && self.connected
                && self.state.connection == Connection::Unresponsive =>
            {
                ("接收器已连接，正在等待鼠标唤醒".into(), MUTED)
            }
            (Err(msg), _) | (_, Some(msg)) => (msg.clone(), ERROR),
            (Ok(msg), _) => (msg.clone(), ACCENT),
        };
        row()
            .size_full()
            .font_family("Microsoft YaHei UI")
            .text_size(px(14.))
            .text_color(rgb(INK))
            .child(self.navigation(cx))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .bg(rgb(CANVAS))
                    .px_7()
                    .pt_5()
                    .gap_4()
                    .child(head)
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scrollbar()
                            .id(("content", self.page))
                            .child(content),
                    )
                    .child(
                        row()
                            .justify_between()
                            .pb_4()
                            .gap_2()
                            .child(hint(message).text_color(rgb(color)))
                            .child(hint(
                                self.state.values.updated.map_or(String::new(), |stamp| {
                                    format!("电量更新于 {}", local_time(stamp))
                                }),
                            )),
                    ),
            )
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
