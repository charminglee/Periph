use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};
use std::{fs, io};

use device_core::gamepad::{ChargeStatus, Gamepad, GamepadSnapshot, Model, Transport};
use device_core::keyboard::KeyboardSnapshot;
use device_core::{Connection, DeviceImage, Snapshot};
use nyui_lite::presets::TrayFlyout;
use nyui_lite::tokens::{Color, Shadow, ThemeTokens, TypeStyle};
use nyui_lite::ui::{Align, FontRole, ImageFit, ImageId, Length, Node, Rect, Text};
use nyui_lite::widgets::{battery_glyph, card, divider_h, flyout_shell, progress_bar, well};
use nyui_win32::dpi::{ScreenRect, cursor_position};
use nyui_win32::tray::{TrayEvent, TrayHandle};
use periph::platform::custom::{self, Customizations};
use periph::theme::{ATK_ORANGE, RAZER_GREEN, theme_tokens};
use tokio::sync::watch;

use super::{TrayBattery, keyboard_tags};

const MOUSE: ImageId = ImageId(1);
const MOUSE_OFFLINE: ImageId = ImageId(2);
const KEYBOARD: ImageId = ImageId(3);
const KEYBOARD_OFFLINE: ImageId = ImageId(4);
const GAMEPAD_THUMBNAILS: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/gamepad-thumbnails.rs"));
const THUMBNAILS: [(ImageId, &[u8]); 4] = [
    (MOUSE, include_bytes!("../../../assets/phantom-w-tray.png")),
    (
        MOUSE_OFFLINE,
        include_bytes!("../../../assets/phantom-w-tray-offline.png"),
    ),
    (KEYBOARD, include_bytes!("../../../assets/nothing68-tray.png")),
    (
        KEYBOARD_OFFLINE,
        include_bytes!("../../../assets/nothing68-tray-offline.png"),
    ),
];
const FILL: Length = Length::Fill(1.);
const CHARGING: Color = Color::rgb(0x38BDF8);

fn gamepad_thumbnails() -> impl Iterator<Item=(&'static str, ImageId, &'static [u8])> {
    GAMEPAD_THUMBNAILS
        .iter()
        .enumerate()
        .map(|(i, &(name, data))| (name, ImageId((THUMBNAILS.len() + 1 + i) as u64), data))
}

#[derive(Default)]
struct CustomCards {
    settings: Customizations,
    images:   HashMap<String, ImageId>,
}

impl CustomCards {
    fn refresh(&mut self, window: &mut TrayFlyout, dir: &Path, pads: &[Gamepad]) {
        if let Ok(saved) = Customizations::load(dir) {
            self.settings = saved;
        }
        let images = self
            .settings
            .mouse
            .image
            .iter()
            .chain(&self.settings.keyboard.image)
            .chain(pads.iter().filter_map(|pad| pad.image.as_ref()))
            .filter(|image| image.valid_file())
            .map(|image| image.file.as_str())
            .collect::<HashSet<_>>();
        self.images.retain(|file, &mut id| {
            let keep = images.contains(file.as_str()) && dir.join(file).is_file();
            if !keep {
                window.remove_image(id);
            }
            keep
        });
        let mut next = self
            .images
            .values()
            .map(|id| id.0)
            .max()
            .unwrap_or((THUMBNAILS.len() + GAMEPAD_THUMBNAILS.len()) as u64);
        for file in images {
            let path = dir.join(file);
            if self.images.contains_key(file) || !path.is_file() {
                continue;
            }
            if let Ok(bytes) = fs::read(path.with_extension("thumb.png"))
                && window.load_image(ImageId(next + 1), &bytes).is_ok()
            {
                next += 1;
                self.images.insert(file.to_owned(), ImageId(next));
            }
        }
    }

    fn thumbnail(&self, image: Option<&DeviceImage>, fallback: ImageId) -> ImageId {
        image
            .and_then(|i| self.images.get(&i.file))
            .copied()
            .unwrap_or(fallback)
    }
}

pub(super) struct Flyout {
    window:   TrayFlyout,
    theme:    ThemeTokens,
    custom:   CustomCards,
    deadline: Option<Instant>,
}

impl Flyout {
    pub(super) fn new() -> io::Result<Self> {
        let mut window = TrayFlyout::new()?;
        for (id, bytes) in THUMBNAILS {
            window.load_image(id, bytes)?;
        }
        for (_, id, bytes) in gamepad_thumbnails() {
            window.load_image(id, bytes)?;
        }
        Ok(Self {
            window,
            theme: theme_tokens(),
            custom: CustomCards::default(),
            deadline: None,
        })
    }

    pub(super) fn on_event(&mut self, event: TrayEvent, now: Instant) {
        match event {
            TrayEvent::PointerEntered if !self.window.is_visible() => {
                self.deadline = Some(now + Duration::from_secs(1));
            },
            TrayEvent::ContextMenu | TrayEvent::PrimaryClick | TrayEvent::TaskbarCreated => {
                self.hide();
            },
            _ => {},
        }
    }

    pub(super) fn hide(&mut self) {
        self.deadline = None;
        self.window.hide();
    }

    pub(super) fn wait_ms(&self) -> u32 {
        if self.deadline.is_some() { 25 } else { 100 }
    }

    fn take_anchor(&mut self, now: Instant, hovered: Option<ScreenRect>) -> Option<ScreenRect> {
        let deadline = self.deadline?;
        if hovered.is_none() || now >= deadline {
            self.deadline = None;
            return hovered;
        }
        None
    }

    pub(super) fn poll(
        &mut self,
        tray: &TrayHandle,
        state: &watch::Receiver<Snapshot>,
        keyboard: &watch::Receiver<KeyboardSnapshot>,
        pads: &watch::Receiver<GamepadSnapshot>,
        changed: bool,
    ) -> io::Result<()> {
        self.window.poll()?;
        let anchor = if self.deadline.is_some() {
            // 托盘只发进入事件，等待期间离开也要取消，避免返回时沿用上次计时。
            let hovered = tray
                .icon_rect()
                .ok()
                .filter(|rect| cursor_position().is_ok_and(|p| rect.contains(p)));
            if hovered.is_none() {
                tray.reset_hover();
            }
            self.take_anchor(Instant::now(), hovered)
        } else {
            None
        };
        if anchor.is_some() || (changed && self.window.is_visible()) {
            let pads = pads.borrow();
            if let Ok(dir) = custom::directory() {
                self.custom.refresh(&mut self.window, &dir, &pads.devices);
            }
            let root = panel(
                &self.theme,
                std::slice::from_ref(&state.borrow()),
                &keyboard.borrow(),
                &pads.devices,
                &self.custom,
            );
            match anchor {
                Some(rect) => self.window.show_at(&root, rect)?,
                None => self.window.update(&root)?,
            }
        }
        Ok(())
    }
}

fn mono(theme: &ThemeTokens, content: impl Into<String>) -> Text {
    Text::new(theme, content)
        .font(theme, FontRole::Mono)
        .style(theme.typography.hint)
}

fn panel(
    theme: &ThemeTokens,
    devices: &[Snapshot],
    keyboard: &KeyboardSnapshot,
    pads: &[Gamepad],
    custom: &CustomCards,
) -> Node {
    let mut sorted: Vec<_> = devices.iter().collect();
    sorted.sort_by_key(|s| TrayBattery::read(s).priority());
    let online = sorted.iter().filter(|s| s.connection == Connection::Online).count()
        + usize::from(keyboard.connection == Connection::Online)
        + pads.iter().filter(|p| p.connection == Connection::Online).count();
    let c = theme.colors;
    let header = Node::row()
        .width(FILL)
        .height(Length::Fixed(35.))
        .align(Align::Start, Align::Center)
        .padding(12., 0.)
        .gap(8.)
        .child(Node::canvas(15., 15., |p| {
            p.fill_rounded_rect(Rect::new(2.4, 3., 3.4, 3.4), 0.75, c.accent);
            p.fill_rounded_rect(Rect::new(8.5, 3., 3.4, 3.4), 0.75, c.accent.opacity(0.45));
            p.fill_rounded_rect(Rect::new(5.45, 8.5, 3.4, 3.4), 0.75, c.accent);
        }))
        .child(
            Text::new(theme, "Periph")
                .font(theme, FontRole::Display)
                .weight(theme.typography.semibold)
                .node()
                .width(FILL),
        )
        .child(
            mono(theme, format!("{online}/{} 在线", sorted.len() + 1 + pads.len()))
                .color(c.control_thumb)
                .node(),
        );

    flyout_shell(theme)
        .width(Length::Fixed(332.))
        .background(Color::rgb(0x161619))
        .padding(1., 1.)
        .gap(0.)
        .shadows([
            Shadow {
                color: Color::rgba(0, 0.10),
                offset: (0., 4.),
                blur_radius: 20.,
                ..Default::default()
            },
            Shadow {
                color: Color::rgba(0, 0.16),
                spread_radius: 1.,
                blur_radius: 2.,
                ..Default::default()
            },
            Shadow {
                color: Color::rgba(0xFFFFFF, 0.04),
                inset: true,
                ..Default::default()
            },
        ])
        .child(header)
        .child(divider_h(theme))
        .child(
            Node::column()
                .width(FILL)
                .padding(10., 10.)
                .gap(8.)
                .children(sorted.into_iter().map(|s| mouse_card(theme, s, custom)))
                .child(keyboard_card(theme, keyboard, custom))
                .children(pads.iter().map(|pad| gamepad_card(theme, pad, custom))),
        )
}

fn device_card(theme: &ThemeTokens) -> Node {
    card(theme)
        .width(FILL)
        .background(theme.colors.surface)
        .padding(13., 13.)
        .gap(10.)
}

fn device_title(
    theme: &ThemeTokens,
    brand: &str,
    brand_color: Color,
    online: bool,
    connection: &str,
    model: &str,
    (image, opacity): (ImageId, f32),
) -> Node {
    let c = theme.colors;
    let detail = |label| {
        mono(theme, label).style(TypeStyle {
            size:        10.,
            line_height: 13.,
            weight:      theme.typography.regular,
        })
    };
    let protocol = Node::row()
        .width(FILL)
        .gap(6.)
        .child(
            detail(brand)
                .weight(theme.typography.semibold)
                .color(if online { brand_color } else { c.control_thumb })
                .node(),
        )
        .child(detail("·").color(Color::rgb(0x52525B)).node())
        .child(detail(connection).color(c.control_thumb).node().width(FILL));
    let name = Text::new(theme, model)
        .font(theme, FontRole::Display)
        .color(if online { c.text } else { c.control_thumb })
        .style(TypeStyle {
            size:        13.5,
            line_height: 19.,
            weight:      theme.typography.semibold,
        });
    Node::row()
        .width(FILL)
        .align(Align::Start, Align::Center)
        .gap(10.)
        .child(
            Node::column()
                .width(FILL)
                .gap(2.)
                .child(protocol)
                .child(name.node().width(FILL)),
        )
        .child(
            well(theme)
                .size(36., 36.)
                .background(Color::rgb(0x111111))
                .child(Node::image(image, ImageFit::Contain, if online { opacity } else { 0.3 }).size(28., 28.)),
        )
}

fn mouse_card(theme: &ThemeTokens, state: &Snapshot, custom: &CustomCards) -> Node {
    let c = theme.colors;
    let online = state.connection == Connection::Online;
    let connection = match state.connection {
        Connection::Missing => "未检测到接收器",
        Connection::Unresponsive => "HyperSpeed · 等待唤醒",
        Connection::Online if state.idle => "HyperSpeed · 等待唤醒",
        Connection::Online => "HyperSpeed · 2.4 GHz",
    };
    let mouse = &custom.settings.mouse;
    let name = mouse.alias.clone().unwrap_or_else(|| format!("{} 幻影白", state.model));
    let image = custom.thumbnail(mouse.image.as_ref(), if online { MOUSE } else { MOUSE_OFFLINE });
    let title = device_title(
        theme,
        "RAZER",
        Color::rgb(RAZER_GREEN),
        online,
        connection,
        &name,
        (image, if state.idle { 0.65 } else { 1. }),
    );
    let battery = TrayBattery::read(state);
    let level = battery.level.unwrap_or_default();
    let (color, status) = match state.connection {
        Connection::Missing => (c.control_thumb, "未连接"),
        Connection::Unresponsive => (c.control_thumb, "等待唤醒"),
        _ if battery.level.is_none() => (c.control_thumb, "电量未知"),
        _ if battery.charging => (CHARGING, "充电中"),
        _ if battery.is_low() => (Color::rgb(0xFACC15), "电量偏低"),
        _ if state.idle => (c.text_muted, "休眠中"),
        _ if state.values.charging.is_none() => (c.success, "充电状态未知"),
        _ => (c.success, "未充电"),
    };
    let percent = battery.level.map_or_else(|| "—".into(), |p| format!("{p}%"));
    let mut tags = Node::wrap().width(FILL).gap(6.);
    let last = if online {
        if let Some(dpi) = state.values.dpi {
            tags = tags.child(pill(theme, format!("{dpi} DPI")));
        }
        if let Some(hz) = state.values.polling {
            tags = tags.child(pill(theme, format!("{hz} Hz")));
        }
        state.profile_label()
    } else {
        connection
    };
    tags = tags.child(pill(theme, last).width(Length::FillLine { min_width: 72. }));
    device_card(theme)
        .child(battery_header(
            theme,
            title,
            level,
            battery.charging,
            color,
            percent,
            status,
        ))
        .child(tags)
}

fn battery_header(
    theme: &ThemeTokens,
    title: Node,
    level: u8,
    charging: bool,
    color: Color,
    percent: String,
    status: &str,
) -> Node {
    let readout = Node::row()
        .align(Align::Start, Align::Center)
        .gap(8.)
        .child(battery_glyph(level, charging, color))
        .child(
            mono(theme, percent)
                .style(TypeStyle {
                    size:        16.,
                    line_height: 16.,
                    weight:      theme.typography.bold,
                })
                .node(),
        )
        .child(
            Text::new(theme, status)
                .style(theme.typography.hint)
                .color(theme.colors.control_thumb)
                .node(),
        );
    let progress = progress_bar(theme, f32::from(level) / 100., color)
        .height(Length::Fixed(5.))
        .background(Color::rgb(0x232327));
    Node::column()
        .width(FILL)
        .gap(6.)
        .child(title)
        .child(readout)
        .child(progress)
}

fn keyboard_card(theme: &ThemeTokens, state: &KeyboardSnapshot, custom: &CustomCards) -> Node {
    let online = state.connection == Connection::Online;
    let keyboard = &custom.settings.keyboard;
    let image = custom.thumbnail(
        keyboard.image.as_ref(),
        if online { KEYBOARD } else { KEYBOARD_OFFLINE },
    );
    let connection = if online { "USB · 有线连接" } else { "USB · 有线" };
    let title = device_title(
        theme,
        "ATK",
        Color::rgb(ATK_ORANGE),
        online,
        connection,
        keyboard.alias.as_deref().unwrap_or(vendor_atk::MODEL),
        (image, 1.),
    );
    let labels = keyboard_tags(state, false);
    let mut tags = Node::wrap().width(FILL).gap(6.);
    for (index, label) in labels.iter().enumerate() {
        let mut tag = pill(theme, label);
        if index + 1 == labels.len() {
            tag = tag.width(Length::FillLine { min_width: 88. });
        }
        tags = tags.child(tag);
    }
    device_card(theme).child(title).child(tags)
}

fn gamepad_card(theme: &ThemeTokens, pad: &Gamepad, custom: &CustomCards) -> Node {
    let image = match pad.model {
        Model::DualSense => &format!("dualsense-{}", pad.color_code.as_deref().unwrap_or("00")),
        Model::XboxSeries => "xbox-series",
        Model::XboxOneS => "xbox-one-s",
        Model::XboxElite2 => "xbox-elite-2",
    };
    let (_, thumbnail, _) = gamepad_thumbnails()
        .find(|(name, _, _)| name.eq_ignore_ascii_case(image))
        .or_else(|| gamepad_thumbnails().find(|(name, _, _)| *name == "dualsense-00"))
        .expect("缺少手柄默认缩略图");
    let (brand, color) = if pad.model.is_sony() {
        ("PS5", Color::rgb(0x88B9FF))
    } else {
        ("XBOX", Color::rgb(0x107B10))
    };
    let connection = match (&pad.connection, pad.transport) {
        (Connection::Missing, _) => "离线",
        (Connection::Unresponsive, _) => "暂不可用",
        (_, Transport::Usb) => "USB · 有线连接",
        (_, Transport::Bluetooth) => "蓝牙 · 无线连接",
        (_, Transport::Unknown) => pad.transport.label(),
    };
    let title = device_title(
        theme,
        brand,
        color,
        pad.connection == Connection::Online,
        connection,
        &pad.name,
        (custom.thumbnail(pad.image.as_ref(), thumbnail), 1.),
    );
    let Some((battery, percent, status)) = pad.battery_display() else {
        return device_card(theme).child(title);
    };
    let charging = battery.status == ChargeStatus::Charging;
    let color = if charging { CHARGING } else { theme.colors.success };
    device_card(theme).child(battery_header(
        theme,
        title,
        battery.level,
        charging,
        color,
        percent,
        status,
    ))
}

fn pill(theme: &ThemeTokens, text: impl Into<String>) -> Node {
    mono(theme, text)
        .weight(theme.typography.medium)
        .color(theme.colors.accent_pressed)
        .align(Align::Center, Align::Center)
        .node()
        .height(Length::Fixed(22.))
        .padding(10., 0.)
        .background(theme.colors.surface_muted)
        .radius(theme.metrics.radius.full)
        .border(theme.metrics.border, Color::rgba(0xFFFFFF, 0.08))
}

#[cfg(test)]
#[path = "../../tests/bin/periph-agent/flyout.rs"]
mod tests;
