use crate::platform;
use anyhow::{Context, Result, ensure};
use device_core::{
    Snapshot,
    lighting::{Effect, Lighting},
};
use std::{
    sync::atomic::Ordering::Relaxed,
    time::{Duration, Instant},
};
use vendor_razer::Mouse;

#[derive(Default)]
pub(super) struct Lamps {
    saved: Option<[[u8; 12]; 2]>,
    meter: Option<platform::Audio>,
    last: Option<[[u8; 3]; 12]>,
    click: Option<Instant>,
    started: Option<Instant>,
    preview_until: Option<Instant>,
}

impl Lamps {
    pub fn owns_frames(&self) -> bool {
        self.saved.is_some()
    }

    fn enter(&mut self, mouse: &Mouse) -> Result<()> {
        if self.saved.is_none() {
            let current = mouse.effects(0)?;
            let saved = if current.iter().any(|v| v[2] == 8) {
                mouse.effects(1)?
            } else {
                current
            };
            ensure!(saved.iter().all(|v| v[2] != 8), "未能取得可恢复的设备预设");
            mouse.start_frames()?;
            self.saved = Some(saved);
        }
        self.last = None;
        Ok(())
    }

    pub fn restore(&mut self, mouse: &Mouse) -> Result<()> {
        if let Some(saved) = self.saved
            && mouse.effects(0)?.iter().all(|d| d[2] == 8)
        {
            mouse.set_effects(&saved)?;
        }
        *self = Self::default();
        Ok(())
    }

    pub fn apply(&mut self, mouse: &Mouse, state: &mut Snapshot, lights: Lighting) -> Result<()> {
        lights.validate()?;
        ensure!(!state.lights_hidden, "请先唤醒灯光");
        if lights.native() {
            mouse.set_lighting(&lights)?;
            *self = Self::default();
        } else {
            let meter = if lights.uses(Effect::Audio) {
                Some(platform::Audio::new().context("无法读取系统播放电平")?)
            } else {
                None
            };
            self.enter(mouse)?;
            self.meter = meter;
            self.started = Some(Instant::now());
            self.click = None;
            self.preview_until = None;
            platform::CLICKED.store(false, Relaxed);
            if let Err(e) = self.paint(mouse, &lights) {
                self.restore(mouse)?;
                state.lighting = mouse.read_lighting().ok();
                state.preview_zone = None;
                return Err(e);
            }
        }
        state.preview_zone = None;
        state.lighting = Some(lights);
        Ok(())
    }

    pub fn preview(
        &mut self,
        mouse: &Mouse,
        state: &mut Snapshot,
        index: usize,
        color: [u8; 3],
    ) -> Result<()> {
        ensure!(index < 12, "该灯区不存在");
        ensure!(
            !state.lights_hidden && state.values.brightness.is_some_and(|v| v > 0),
            "请先打开灯光"
        );
        self.enter(mouse)?;
        let mut frame = [[0; 3]; 12];
        frame[index] = color;
        if let Err(e) = mouse.frame(&frame) {
            self.resume(mouse, state)?;
            return Err(e);
        }
        state.preview_zone = Some(index);
        self.preview_until = Some(Instant::now() + Duration::from_secs(3));
        Ok(())
    }

    pub fn needs_frame(&self, state: &Snapshot) -> bool {
        self.started.is_some()
            && state.preview_zone.is_none()
            && !state.lights_hidden
            && !state.idle
            && state.values.brightness != Some(0)
            && state
                .lighting
                .as_ref()
                .is_some_and(|l| l.dynamic() || self.last.is_none())
    }

    pub fn paint(&mut self, mouse: &Mouse, lights: &Lighting) -> Result<()> {
        if platform::CLICKED.swap(false, Relaxed) {
            self.click = Some(Instant::now())
        }
        let age = self.click.map_or(100., |v| v.elapsed().as_secs_f32());
        let time = self
            .started
            .context("未启用分区灯光")?
            .elapsed()
            .as_secs_f32();
        let audio = self
            .meter
            .as_ref()
            .map(platform::Audio::level)
            .transpose()?
            .unwrap_or_default();
        let pixels = lights.frame(time, age, audio);
        if self.last != Some(pixels) {
            mouse.frame(&pixels)?;
            self.last = Some(pixels);
        }
        Ok(())
    }

    pub fn invalidate(&mut self) {
        self.last = None;
    }

    fn resume(&mut self, mouse: &Mouse, state: &mut Snapshot) -> Result<()> {
        if self.started.is_none() {
            self.restore(mouse)?;
        } else if let Some(lights) = &state.lighting {
            self.last = None;
            self.paint(mouse, lights)?;
        }
        state.preview_zone = None;
        state.lights_hidden = false;
        self.preview_until = None;
        Ok(())
    }

    pub fn visibility(&mut self, mouse: &Mouse, state: &mut Snapshot, idle: u32) -> Result<()> {
        let p = &state.preferences;
        let off = p.display_off && platform::DISPLAY_OFF.load(Relaxed)
            || p.lights_idle > 0 && idle >= p.lights_idle as u32 * 60;
        if off && !state.lights_hidden && state.values.brightness.is_some_and(|v| v > 0) {
            // 临时熄灯只发一帧黑色，避免把零亮度存入鼠标。
            self.enter(mouse)?;
            if let Err(e) = mouse.frame(&[[0; 3]; 12]) {
                self.resume(mouse, state)?;
                return Err(e);
            }
            state.lights_hidden = true;
            self.preview_until = None;
            state.preview_zone = None;
        } else if (!off && state.lights_hidden)
            || self.preview_until.is_some_and(|v| Instant::now() >= v)
        {
            self.resume(mouse, state)?;
        }
        Ok(())
    }
}
