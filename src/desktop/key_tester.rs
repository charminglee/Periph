use std::collections::{BTreeSet, VecDeque};
use std::sync::LazyLock;
use std::time::Instant;

use device_core::macros::key_code;
use vendor_atk::layout::KEYS;

use super::*;

// 沿用 ATK 布局的 1/4 键宽单位，空名称为键区间隔。
#[rustfmt::skip]
const ANSI: [&[(&str, u8)]; 6] = [
    &[("ESC", 4), ("", 4), ("F1", 4), ("F2", 4), ("F3", 4), ("F4", 4), ("", 2),
      ("F5", 4), ("F6", 4), ("F7", 4), ("F8", 4), ("", 2), ("F9", 4), ("F10", 4), ("F11", 4), ("F12", 4),
      ("", 1), ("PrintScreen", 4), ("ScrollLock", 4), ("Pause", 4)],
    &[("`", 4), ("1", 4), ("2", 4), ("3", 4), ("4", 4), ("5", 4), ("6", 4), ("7", 4), ("8", 4),
      ("9", 4), ("0", 4), ("-", 4), ("=", 4), ("BKSP", 8), ("", 1), ("INS", 4), ("Home", 4), ("PGUP", 4),
      ("", 1), ("NumLock", 4), ("NumDivide", 4), ("NumMultiply", 4), ("NumMinus", 4)],
    &[("TAB", 6), ("Q", 4), ("W", 4), ("E", 4), ("R", 4), ("T", 4), ("Y", 4), ("U", 4), ("I", 4),
      ("O", 4), ("P", 4), ("[", 4), ("]", 4), ("\\", 6), ("", 1), ("DEL", 4), ("End", 4), ("PGDN", 4),
      ("", 1), ("Num7", 4), ("Num8", 4), ("Num9", 4), ("NumPlus", 4)],
    &[("CAPS", 7), ("A", 4), ("S", 4), ("D", 4), ("F", 4), ("G", 4), ("H", 4), ("J", 4), ("K", 4), ("L", 4),
      (";", 4), ("'", 4), ("ENTER", 9), ("", 14), ("Num4", 4), ("Num5", 4), ("Num6", 4)],
    &[("LSHIFT", 9), ("Z", 4), ("X", 4), ("C", 4), ("V", 4), ("B", 4), ("N", 4), ("M", 4),
      (",", 4), (".", 4), ("/", 4), ("RSHIFT", 11), ("", 5), ("UP", 4), ("", 5),
      ("Num1", 4), ("Num2", 4), ("Num3", 4), ("NumEnter", 4)],
    &[("LCTRL", 5), ("LWIN", 5), ("LALT", 5), ("SPACE", 25), ("RALT", 5), ("RWIN", 5), ("Menu", 5), ("RCTRL", 5),
      ("", 1), ("LEFT", 4), ("DOWN", 4), ("RIGHT", 4), ("", 1), ("Num0", 8), ("NumDecimal", 4)],
];

struct Cap {
    name:   &'static str,
    vk:     u16,
    x:      u8,
    y:      u8,
    width:  u8,
    height: u8,
}

fn layout(rows: impl Iterator<Item=(usize, &'static str, u8)>, function_row: bool) -> Vec<Cap> {
    let mut keys = Vec::new();
    let mut offsets = [0; 6];
    for (row, name, width) in rows {
        let x = offsets[row];
        offsets[row] += width;
        if name.is_empty() {
            continue;
        }
        let alias = match name {
            "CAPS" => "CapsLock",
            "BKSP" => "Backspace",
            "DEL" => "Delete",
            "INS" => "Insert",
            "PGUP" => "PageUp",
            "PGDN" => "PageDown",
            "LCTRL" => "Ctrl",
            "LALT" => "Alt",
            "LSHIFT" => "Shift",
            "LWIN" => "Win",
            _ => name,
        };
        let vk = match name {
            "FN" => 0,
            "NumEnter" => key_input::NUMPAD_ENTER,
            _ => vendor_razer::virtual_key(key_code(alias).expect("键位缺少 HID 编码")),
        };
        keys.push(Cap {
            name,
            vk,
            x,
            y: row as u8 * 4 + if function_row && row > 0 { 2 } else { 0 },
            width,
            height: if matches!(name, "NumEnter" | "NumPlus") { 8 } else { 4 },
        });
    }
    keys
}

static FULL: LazyLock<Vec<Cap>> = LazyLock::new(|| {
    layout(
        ANSI.iter()
            .enumerate()
            .flat_map(|(row, keys)| keys.iter().map(move |&(name, width)| (row, name, width))),
        true,
    )
});
static ATK: LazyLock<Vec<Cap>> =
    LazyLock::new(|| layout(KEYS.iter().map(|key| (key.row, key.name, key.width_quarters)), false));

fn legend(name: &'static str) -> &'static str {
    match name {
        "`" => "~\n`",
        "1" => "!\n1",
        "2" => "@\n2",
        "3" => "#\n3",
        "4" => "$\n4",
        "5" => "%\n5",
        "6" => "^\n6",
        "7" => "&\n7",
        "8" => "*\n8",
        "9" => "(\n9",
        "0" => ")\n0",
        "-" => "_\n-",
        "=" => "+\n=",
        "[" => "{\n[",
        "]" => "}\n]",
        "\\" => "|\n\\",
        ";" => ":\n;",
        "'" => "\"\n'",
        "," => "<\n,",
        "." => ">\n.",
        "/" => "?\n/",
        "PrintScreen" => "Prt",
        "ScrollLock" => "Scr",
        "Pause" => "Pau",
        "NumLock" => "Num",
        "NumDivide" => "/",
        "NumMultiply" => "*",
        "NumMinus" => "−",
        "NumPlus" => "+",
        "NumEnter" => "↵",
        "NumDecimal" => ".",
        "LCTRL" | "RCTRL" => "Ctrl",
        "LSHIFT" | "RSHIFT" => "Shift",
        "LWIN" | "RWIN" => "Win",
        "LALT" | "RALT" => "Alt",
        "PGUP" => "PgUp",
        "PGDN" => "PgDn",
        "BKSP" => "Backspace",
        "CAPS" => "Caps",
        "ENTER" => "Enter",
        "SPACE" => "Space",
        "LEFT" => "←",
        "UP" => "↑",
        "RIGHT" => "→",
        "DOWN" => "↓",
        _ => name.strip_prefix("Num").unwrap_or(name),
    }
}

struct KeyEvent {
    time: SharedString,
    name: SharedString,
    down: bool,
}

#[derive(Default)]
pub(super) struct KeyTester {
    compact: bool,
    held:    BTreeSet<u16>,
    tested:  BTreeSet<u16>,
    total:   u64,
    recent:  VecDeque<Instant>,
    log:     VecDeque<KeyEvent>,
}

impl KeyTester {
    pub(super) fn key(&mut self, vk: u16, down: bool, now: Instant) -> bool {
        if vk == 0 {
            return false;
        }
        if down {
            if !self.held.insert(vk) {
                return false;
            }
            self.tested.insert(vk);
            self.total += 1;
            while self
                .recent
                .front()
                .is_some_and(|&stamp| now.duration_since(stamp).as_secs() >= 60)
            {
                self.recent.pop_front();
            }
            self.recent.push_back(now);
        } else if !self.held.remove(&vk) {
            return false;
        }
        let name = FULL
            .iter()
            .find(|key| key.vk == vk)
            .map_or_else(|| format!("VK {vk:02X}").into(), |key| key.name.into());
        self.log.push_front(KeyEvent {
            time: jiff::ZonedDateTime::now().strftime("%T%.3f").to_string().into(),
            name,
            down,
        });
        self.log.truncate(100);
        true
    }

    pub(super) fn interrupt(&mut self) {
        self.held.clear();
    }

    pub(super) fn ticking(&self) -> bool {
        self.recent.back().is_some_and(|stamp| stamp.elapsed().as_secs() <= 60)
    }

    fn activity(&self, now: Instant) -> [u32; 30] {
        let mut bins = [0; 30];
        for &stamp in &self.recent {
            let seconds = now.duration_since(stamp).as_secs();
            if seconds < 60 {
                bins[29 - (seconds / 2) as usize] += 1;
            }
        }
        bins
    }

    fn board(&self, keys: &[Cap], pitch: f32, cx: &App) -> Card {
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let columns = if self.compact { 64. } else { 90. };
        let height = if self.compact { 5. } else { 6.5 };
        let inset = px(if pitch < 40. { 1.5 } else { 2. });
        let released = c.success.opacity(0.15);
        let grid = div()
            .debug_selector(|| "key-test-board".into())
            .relative()
            .m(-inset)
            .h(px(pitch * height))
            .children(keys.iter().map(|cap| {
                let (bg, fg, border) = if self.held.contains(&cap.vk) {
                    (c.accent, c.on_accent, c.accent)
                } else if self.tested.contains(&cap.vk) {
                    (released, c.success, c.success.opacity(0.4))
                } else {
                    (c.surface_hover, c.text_muted, c.border)
                };
                let label = legend(cap.name);
                let font = if label.len() >= 4 && cap.width <= 8 { 9. } else { 11. };
                div()
                    .absolute()
                    .left(relative(f32::from(cap.x) / columns))
                    .top(px(pitch * f32::from(cap.y) / 4.))
                    .w(relative(f32::from(cap.width) / columns))
                    .h(px(pitch * f32::from(cap.height) / 4.))
                    .p(inset)
                    .child(
                        row()
                            .debug_selector(|| format!("key-test-{}", cap.name))
                            .size_full()
                            .justify_center()
                            .rounded(px(5.))
                            .border_1()
                            .border_color(border)
                            .bg(bg)
                            .text_color(fg)
                            .font_weight(FontWeight::MEDIUM)
                            .text_size(px(font + ((pitch - 36.) / 10.).clamp(0., 2.)))
                            .line_height(px(if pitch < 36. { 12. } else { 14. }))
                            .text_center()
                            .when(cap.vk == 0, |el| el.opacity(0.5))
                            .child(label),
                    )
            }));
        let states = [("按下", c.accent), ("已释放", released), ("未测试", c.surface_hover)];
        let tested = keys.iter().filter(|cap| self.tested.contains(&cap.vk)).count();
        let total = keys.iter().filter(|cap| cap.vk != 0).count();
        let bins = self.activity(Instant::now());
        let peak = bins.into_iter().max().unwrap_or(0).max(1) as f32;
        let chart = row().h(px(26.)).items_end().gap(px(1.)).children(bins.map(|count| {
            div()
                .w(px(3.))
                .h(px((26. * count as f32 / peak).max(2.)))
                .rounded(px(1.))
                .bg(if count == 0 { c.border } else { c.success })
        }));
        let footer = row()
            .h(px(28.))
            .gap(px(16.))
            .children(states.map(|(name, color)| {
                row()
                    .gap(px(6.))
                    .child(
                        div()
                            .size(px(13.))
                            .rounded(px(3.))
                            .border_1()
                            .border_color(c.border)
                            .bg(color),
                    )
                    .child(hint(name, cx))
            }))
            .child(hint(format!("已测 {tested} / {total}"), cx))
            .child(div().flex_1())
            .child(
                row().gap(px(8.)).child(hint("APM", cx)).child(
                    title(bins.iter().sum::<u32>().to_string(), cx)
                        .font_family(theme.typography.mono_family.clone())
                        .text_size(px(19.)),
                ),
            )
            .child(chart);
        card().child(grid).child(Divider::new()).child(footer)
    }

    fn event_log(&self, cx: &App) -> Div {
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        if self.log.is_empty() {
            return row()
                .size_full()
                .justify_center()
                .gap(px(8.))
                .child(IconSource::from(IconName::Keyboard).render(px(18.), c.text_muted))
                .child(hint("按下任意键开始测试", cx));
        }
        column().pr(px(10.)).children(self.log.iter().map(|event| {
            let color = if event.down { c.success } else { c.text_muted };
            row()
                .h(px(30.))
                .gap(px(12.))
                .child(hint(event.time.clone(), cx).font_family(theme.typography.mono_family.clone()))
                .child(
                    div()
                        .bg(c.surface_hover)
                        .border_1()
                        .border_color(c.border)
                        .rounded(px(5.))
                        .min_w(px(24.))
                        .text_center()
                        .text_size(px(11.))
                        .px(px(5.))
                        .child(event.name.clone()),
                )
                .child(div().flex_1())
                .child(hint(if event.down { "按下" } else { "释放" }, cx).text_color(color))
        }))
    }
}

impl Periph {
    pub(super) fn key_test_page(
        &self,
        actions: &mut Option<AnyElement>,
        compact: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let test = &self.key_tester;
        let keys = if test.compact { &ATK } else { &FULL };
        let layout = Segmented::new("key-test-layout", test.compact)
            .label("键盘布局")
            .options([("104 键", false), ("68 键", true)])
            .on_change(cx.listener(|ui, &compact, window, cx| {
                ui.key_tester.compact = compact;
                window.focus(&ui.test_focus, cx);
                cx.notify();
            }));
        let clear = action_button("key-test-clear", "清空")
            .icon(IconName::RotateCw)
            .on_click(cx.listener(|ui, _, window, cx| {
                ui.key_tester = KeyTester {
                    compact: ui.key_tester.compact,
                    ..Default::default()
                };
                window.focus(&ui.test_focus, cx);
                cx.notify();
            }));
        *actions = Some(row().gap(px(10.)).child(layout).child(clear).into_any_element());
        let viewport = window.viewport_size().width;
        let wide = viewport >= px(1250.);
        let log_width = px(268.);
        let border = ThemeManager::current(cx).metrics.border;
        let width = viewport
            - navigation::sidebar_width(compact)
            - (navigation::page_inset(compact) + CARD_X + border) * 2.
            - if wide { log_width + CARD_GAP } else { px(0.) };
        let pitch = if test.compact {
            (width.as_f32() / 16.).clamp(38., 72.)
        } else {
            (width.as_f32() / 22.5).clamp(30., 64.)
        };
        let panel = section("按键日志")
            .action(hint(format!("已按下 {} 次", test.total), cx))
            .when(wide, |el| el.w(log_width))
            .when(!wide, |el| el.h(px(160.)).flex_grow_1().max_h(px(460.)))
            .child(
                ScrollArea::new("key-test-log")
                    .h_0()
                    .flex_grow_1()
                    .child(test.event_log(cx)),
            );
        column()
            .track_focus(&self.test_focus)
            .gap(CARD_GAP)
            .when(!wide, |el| el.flex_grow_1())
            .when(wide, |el| el.flex_row())
            .child(test.board(keys, pitch, cx).when(wide, |el| el.flex_1()))
            .child(panel)
    }
}

#[cfg(test)]
#[path = "../tests/desktop/key_tester.rs"]
mod tests;
