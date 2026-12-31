use std::cell::Cell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Instant;

use super::*;

const TRAIL_LIMIT: usize = 4096;
const MINT: u32 = 0xA7E9D4;
const BARS: usize = 32;
const RANGES: [usize; 4] = [8, 16, 32, 64];
const BINS_PER_MS: usize = BARS / RANGES[0];
const OVERFLOW: usize = RANGES[RANGES.len() - 1] * BINS_PER_MS;

pub(super) struct Trajectory {
    paused:    bool,
    range:     usize,
    trail:     VecDeque<(Point<f32>, bool)>,
    previous:  Option<Instant>,
    samples:   u64,
    intervals: u64,
    latest:    Option<f64>,
    maximum:   f64,
    mean:      f64,
    m2:        f64,
    // 每格 0.25 ms，末格收纳 ≥64 ms 的间隔，切换横轴时可重算全部柱高。
    bins:      [u64; OVERFLOW + 1],
}

impl Default for Trajectory {
    fn default() -> Self {
        Self {
            paused:    false,
            range:     16,
            trail:     VecDeque::new(),
            previous:  None,
            samples:   0,
            intervals: 0,
            latest:    None,
            maximum:   0.,
            mean:      0.,
            m2:        0.,
            bins:      [0; OVERFLOW + 1],
        }
    }
}

impl Trajectory {
    pub(super) fn interrupt(&mut self) {
        self.previous = None;
    }

    fn toggle_pause(&mut self) {
        self.interrupt();
        self.paused = !self.paused;
    }

    fn clear(&mut self) {
        *self = Self {
            range: self.range,
            paused: self.paused,
            ..Default::default()
        };
    }

    fn sample(&mut self, position: Point<f32>, now: Instant) -> bool {
        if self.paused || (self.previous.is_some() && self.trail.back().is_some_and(|p| p.0 == position)) {
            return false;
        }
        let interval = self
            .previous
            .replace(now)
            .map(|last| now.duration_since(last).as_secs_f64() * 1000.)
            .filter(|ms| *ms <= 500.);
        if let Some(ms) = interval {
            self.intervals += 1;
            self.latest = Some(ms);
            self.maximum = self.maximum.max(ms);
            let delta = ms - self.mean;
            self.mean += delta / self.intervals as f64;
            self.m2 += delta * (ms - self.mean);
            self.bins[((ms * BINS_PER_MS as f64) as usize).min(OVERFLOW)] += 1;
        }
        self.samples += 1;
        if self.trail.len() == TRAIL_LIMIT {
            self.trail.pop_front();
        }
        self.trail.push_back((position, interval.is_some()));
        true
    }

    fn histogram(&self) -> [u64; BARS + 1] {
        let mut bars = [0; BARS + 1];
        let width = self.range * BINS_PER_MS / BARS;
        for (i, count) in self.bins.iter().enumerate() {
            bars[(i / width).min(BARS)] += count;
        }
        bars
    }

    fn paint(&self, bounds: Bounds<Pixels>, offset: Pixels, panel_width: Pixels, window: &mut Window) {
        let center = bounds.center() - point(offset * 0.5, px(0.));
        let clearance = bounds.right() - center.x - panel_width - CARD_X - CARD_GAP;
        let diameter = (bounds.size.height * 0.6)
            .min(bounds.size.width * 0.52)
            .min(clearance.max(px(0.)) * 2.);
        let circle = Bounds::centered_at(center, size(diameter, diameter));
        let mint: Hsla = rgb(MINT).into();
        window.paint_quad(outline(circle, mint.opacity(0.13), BorderStyle::Dashed).corner_radii(diameter * 0.5));
        if self.trail.is_empty() {
            return;
        }
        for (w, h) in [(20., 1.), (1., 20.)] {
            window.paint_quad(fill(
                Bounds::centered_at(center, size(px(w), px(h))),
                mint.opacity(0.22),
            ));
        }
        let mut path = PathBuilder::stroke(px(0.9));
        let mut end = center;
        for (i, &(p, connected)) in self.trail.iter().enumerate() {
            end = bounds.origin + point(bounds.size.width * p.x, bounds.size.height * p.y);
            if connected && i != 0 {
                path.line_to(end);
            } else {
                path.move_to(end);
            }
            let age = (self.trail.len() - i) as f32 / TRAIL_LIMIT as f32;
            let dot = Bounds::centered_at(end, size(px(3.2), px(3.2)));
            window.paint_quad(fill(dot, mint.opacity(1. - 0.82 * age)).corner_radii(px(1.6)));
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, mint.opacity(0.25));
        }
        for (size_px, opacity) in [(16., 0.16), (6., 1.)] {
            let dot = Bounds::centered_at(end, size(px(size_px), px(size_px)));
            window.paint_quad(fill(dot, mint.opacity(opacity)).corner_radii(px(size_px * 0.5)));
        }
    }

    fn distribution(&self, compact: bool, cx: &mut Context<Periph>) -> Section {
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let mono = theme.typography.mono_family.clone();
        let mut ranges = SelectMenu::single(
            "trajectory-range-menu",
            self.range,
            cx.listener(|ui, &range, window, cx| {
                ui.trajectory.range = range;
                window.focus(&ui.test_focus, cx);
                cx.notify();
            }),
        );
        for range in RANGES {
            ranges = ranges.option(("trajectory-ms", range), format!("0–{range} ms"), range);
        }
        let range = action_button("trajectory-range", format!("0–{} ms", self.range)).size(ButtonSize::Compact);
        let bars = self.histogram();
        let peak = bars.into_iter().max().unwrap_or(0);
        let plot = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let width = bounds.size.width / (BARS + 1) as f32;
                for i in 0..=2 {
                    let origin = bounds.origin + point(px(0.), bounds.size.height * (i as f32 / 2.));
                    window.paint_quad(fill(Bounds::new(origin, size(bounds.size.width, px(1.))), c.border));
                }
                for (i, count) in bars.into_iter().enumerate() {
                    if count > 0 {
                        let h = (bounds.size.height * (count as f32 / peak as f32)).max(px(1.));
                        let origin = point(bounds.left() + width * i as f32, bounds.bottom() - h);
                        let rect = Bounds::new(origin, size(width - px(1.), h));
                        window.paint_quad(fill(rect, rgb(MINT)).corner_radii(px(0.8)));
                    }
                }
            },
        )
        .size_full()
        .absolute()
        .inset_0();
        let metric = |name, value: f64| {
            column().flex_1().gap(px(2.)).child(hint(name, cx)).child(
                div().font_family(mono.clone()).text_size(px(15.)).child(
                    if self.intervals == 0 {
                        "—".to_owned()
                    } else {
                        format!("{value:.3}")
                    },
                ),
            )
        };
        section("采样间隔分布")
            .w_full()
            .rounded(px(10.))
            .border_color(c.border)
            .bg(c.surface_muted.opacity(0.94))
            .action(hint(format!("{} 个间隔", self.intervals), cx).truncate())
            .child(
                row()
                    .justify_between()
                    .child(hint("横轴范围", cx))
                    .child(div().occlude().child(Select::new(range, "横轴范围").menu(ranges))),
            )
            .child(hint(format!("峰值 {peak} 次"), cx).text_size(px(11.)))
            .child(
                column()
                    .relative()
                    .items_center()
                    .justify_center()
                    .h(px(if compact { 68. } else { 96. }))
                    .child(plot)
                    .when(peak == 0, |el| {
                        el.child(hint("持续移动鼠标，观察分布", cx).px(px(5.)).bg(c.surface_muted))
                    }),
            )
            .child(
                row()
                    .justify_between()
                    .text_size(px(10.))
                    .line_height(px(14.))
                    .text_color(c.text_muted)
                    .font_family(mono.clone())
                    .children((0..4).map(|i| div().child((self.range * i / 4).to_string())))
                    .child(format!("≥{}", self.range)),
            )
            .child(Divider::new())
            .child(
                row()
                    .gap(CARD_GAP)
                    .child(metric("平均间隔 ms", self.mean))
                    .child(metric("标准差 ms", (self.m2 / self.intervals.max(1) as f64).sqrt())),
            )
    }
}

impl Periph {
    pub(super) fn trajectory_shortcut(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.devices_open
            || event.keystroke.modifiers.modified()
            || window.default_prevented()
            || select::has_mounted_select(window.window_handle().window_id(), cx)
        {
            return;
        }
        let key = event.keystroke.key.as_str();
        if !matches!(key, "space" | "c" | "f11") && !(key == "escape" && window.is_fullscreen()) {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
        if !event.is_held {
            match key {
                "space" => self.trajectory.toggle_pause(),
                "c" => self.trajectory.clear(),
                _ => return self.toggle_test_fullscreen(window, cx),
            }
            window.focus(&self.test_focus, cx);
            cx.notify();
        }
    }

    fn toggle_test_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.trajectory.interrupt();
        window.toggle_fullscreen();
        window.focus(&self.test_focus, cx);
        cx.notify();
    }

    pub(super) fn trajectory_page(
        &mut self,
        actions: &mut Option<AnyElement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        if !window.is_window_hovered() {
            self.trajectory.interrupt();
        }
        let t = &self.trajectory;
        let fullscreen = window.is_fullscreen();
        let compact = window.viewport_size().width < px(if fullscreen { 900. } else { 1180. });
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let mono = theme.typography.mono_family.clone();
        let panel_width = px(if compact { 230. } else { 284. });
        let offset = px(if compact { 128. } else { 0. });
        let status = if t.paused {
            "已暂停"
        } else if t.previous.is_some() {
            "正在记录"
        } else {
            "等待移动"
        };
        let metric = |name, value: String| {
            column().gap(px(4.)).child(hint(name, cx)).child(
                div()
                    .font_family(mono.clone())
                    .text_size(px(if compact { 18. } else { 23. }))
                    .line_height(px(28.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(value),
            )
        };
        let ms = |value: Option<f64>| value.map_or_else(|| "—".to_owned(), |v| format!("{v:.2}"));
        let stats = column()
            .absolute()
            .left(CARD_X)
            .top(CARD_Y)
            .gap(CARD_GAP)
            .child(
                row()
                    .gap(px(7.))
                    .text_size(px(12.))
                    .text_color(if t.paused { c.text_muted } else { rgb(MINT).into() })
                    .when(t.paused, |el| el.debug_selector(|| "trajectory-paused".to_owned()))
                    .child(
                        div()
                            .size(px(7.))
                            .rounded_full()
                            .bg(if t.paused { c.text_muted } else { c.success }),
                    )
                    .child(status),
            )
            .child(metric("已记录采样点", t.samples.to_string()))
            .child(metric("最近间隔 ms", ms(t.latest)))
            .child(metric("最大间隔 ms", ms(t.latest.map(|_| t.maximum))));
        *actions = Some(
            row()
                .gap(px(8.))
                .child(
                    action_button("trajectory-pause", if t.paused { "继续" } else { "暂停" })
                        .icon(if t.paused { IconName::Play } else { IconName::Pause })
                        .child(hint("Space", cx))
                        .on_click(cx.listener(|ui, _, window, cx| {
                            ui.trajectory.toggle_pause();
                            window.focus(&ui.test_focus, cx);
                            cx.notify();
                        })),
                )
                .child(
                    action_button("trajectory-clear", "清空")
                        .icon(IconName::RotateCcw)
                        .child(hint("C", cx))
                        .on_click(cx.listener(|ui, _, window, cx| {
                            ui.trajectory.clear();
                            window.focus(&ui.test_focus, cx);
                            cx.notify();
                        })),
                )
                .child(
                    action_button("trajectory-fullscreen", if fullscreen { "退出全屏" } else { "全屏" })
                        .icon(
                            if fullscreen {
                                IconName::Minimize
                            } else {
                                IconName::Maximize
                            },
                        )
                        .child(hint(if fullscreen { "Esc" } else { "F11" }, cx))
                        .on_click(cx.listener(|ui, _, window, cx| {
                            ui.toggle_test_fullscreen(window, cx);
                        })),
                )
                .into_any_element(),
        );
        let area = Rc::new(Cell::new(Bounds::default()));
        let capture = area.clone();
        let view = cx.entity();
        let surface = canvas(
            move |bounds, _, _| capture.set(bounds),
            move |bounds, _, window, cx| view.read(cx).trajectory.paint(bounds, offset, panel_width, window),
        )
        .absolute()
        .inset_0()
        .size_full();
        let board = div()
            .id("trajectory-board")
            .debug_selector(|| "trajectory-canvas".to_owned())
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .rounded(px(12.))
            .border_1()
            .border_color(c.rule)
            .bg(c.surface)
            .cursor(CursorStyle::Crosshair)
            .on_hover(cx.listener(|ui, &hover: &bool, _, cx| {
                if !hover && ui.trajectory.previous.is_some() {
                    ui.trajectory.interrupt();
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener(move |ui, e: &MouseMoveEvent, window, cx| {
                let bounds = area.get();
                if ui.devices_open || !window.is_window_active() || !bounds.contains(&e.position) {
                    ui.trajectory.interrupt();
                    return;
                }
                let p = e.position - bounds.origin;
                let position = point(p.x / bounds.size.width, p.y / bounds.size.height);
                if ui.trajectory.sample(position, Instant::now()) {
                    cx.notify();
                }
            }))
            .child(surface)
            .when(t.samples == 0, |el| {
                el.child(
                    column()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left_0()
                        .right(offset)
                        .justify_center()
                        .items_center()
                        .gap(CARD_GAP)
                        .debug_selector(|| "trajectory-empty".to_owned())
                        .child(hint("轨迹测试", cx).text_color(rgb(MINT)))
                        .child(
                            title(
                                if t.paused {
                                    "按空格继续"
                                } else {
                                    "移动鼠标，开始观察"
                                },
                                cx,
                            )
                            .text_size(px(if compact { 17. } else { 22. }))
                            .line_height(px(30.)),
                        )
                        .child(hint("无需按键，试着匀速画圆", cx)),
                )
            })
            .child(stats)
            .child(
                div()
                    .debug_selector(|| "trajectory-distribution".to_owned())
                    .absolute()
                    .right(CARD_X)
                    .top(CARD_Y)
                    .w(panel_width)
                    .child(t.distribution(compact, cx)),
            );
        column().size_full().track_focus(&self.test_focus).child(board)
    }
}

#[cfg(test)]
#[path = "../tests/desktop/trajectory.rs"]
mod tests;
