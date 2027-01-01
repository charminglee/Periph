use crate::{
    ipc::{Job, Reply},
    platform,
};
use anyhow::{Context, Result, bail, ensure};
use device_core::{Command, Connection, Readings, Setting, Snapshot, timestamp};
use std::{
    sync::atomic::Ordering::Relaxed,
    thread,
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, watch};
use vendor_razer::{MODEL, Mouse};

pub mod gamepad;
pub mod keyboard;
mod lamps;
mod playback;
mod profiles;
use lamps::Lamps;
use profiles::ProfileUpdate;

struct Device {
    mouse: Option<Mouse>,
    state: Snapshot,
    lamps: Lamps,
    player: playback::Player,
    switching: profiles::Switching,
}

impl Device {
    fn disconnect(&mut self, status: Connection, error: Option<String>) {
        self.player = playback::Player::default();
        self.mouse = None;
        if self.state.connection == Connection::Online {
            // 无线鼠标断电时，USB 接收器仍在，未必会收到接口移除或松开事件。
            if status == Connection::Unresponsive {
                platform::clear_receiver_keys();
            }
            self.state.generation += 1;
        }
        self.lamps = Lamps::default();
        self.state.board = Default::default();
        self.state.current_profile = None;
        self.switching = profiles::Switching::default();
        self.state.connection = status;
        self.state.idle = false;
        self.state.lights_hidden = false;
        self.state.preview_zone = None;
        self.state.values = Readings::default();
        self.state.lighting = None;
        self.state.error = error;
    }

    fn refresh(&mut self) -> Result<()> {
        if self.mouse.is_none() {
            match Mouse::connect() {
                Ok(Some(mouse)) => {
                    self.mouse = Some(mouse);
                }
                Ok(None) => {
                    self.disconnect(Connection::Missing, None);
                    return Ok(());
                }
                Err(e) => {
                    self.disconnect(Connection::Unresponsive, Some(format!("{e:#}")));
                    return Err(e);
                }
            }
        }
        let initial = self.state.connection != Connection::Online || self.state.idle;
        let mouse = self.mouse.as_ref().unwrap();
        match mouse.refresh() {
            Ok(values) => {
                if initial {
                    self.refresh_board();
                }
                let mouse = self.mouse.as_ref().unwrap();
                if !self.lamps.owns_frames() {
                    self.state.lighting = mouse.read_lighting().ok();
                } else if self.state.idle
                    && let Ok(current) = mouse.read_lighting()
                {
                    self.lamps = Lamps::default();
                    self.state.lighting = Some(current);
                    self.state.lights_hidden = false;
                    self.state.preview_zone = None;
                }
                if self.state.connection != Connection::Online {
                    self.state.generation += 1;
                }
                self.state.values = values;
                if initial && self.state.board.active.is_some_and(|s| s != 1) {
                    self.state.values.stages = mouse.stages().ok();
                    self.state.values.brightness = mouse.brightness().ok();
                }
                self.state.connection = Connection::Online;
                self.state.error = None;
                Ok(())
            }
            Err(e) => {
                self.disconnect(Connection::Unresponsive, Some(format!("{e:#}")));
                Err(e)
            }
        }
    }

    fn scan_interval(&self, idle: u32) -> Duration {
        let seconds = if self.state.connection == Connection::Missing {
            30
        } else if self.mouse.is_none() {
            if idle > 60 { 30 } else { 4 }
        } else if idle >= 60 {
            90
        } else if self.state.values.charging == Some(true)
            || self
                .state
                .values
                .battery
                .is_some_and(|p| p <= self.state.preferences.low_alert)
        {
            15
        } else {
            30
        };
        Duration::from_secs(seconds)
    }

    fn poll(&mut self, idle: u32) -> Result<()> {
        let Some(mouse) = &self.mouse else {
            return self.refresh();
        };
        if idle >= u32::from(self.state.values.sleep_minutes.unwrap_or(5)) * 60 {
            return Ok(());
        }
        match mouse.battery() {
            Ok(battery) => {
                self.state.values.battery = Some(battery);
                self.state.values.charging = mouse.charging().ok();
                self.state.values.updated = Some(timestamp());
                Ok(())
            }
            Err(e) => {
                self.disconnect(Connection::Unresponsive, Some(format!("{e:#}")));
                Err(e)
            }
        }
    }

    fn execute(&mut self, generation: u64, command: Command) -> Result<()> {
        match command {
            Command::Refresh => {
                if self.state.connection == Connection::Online && !self.state.idle {
                    self.refresh_board();
                }
                return self.refresh();
            }
            Command::Autostart(on) => {
                platform::set_autostart(on)?;
                self.state.autostart = platform::autostart();
                return Ok(());
            }
            Command::Shutdown => {
                self.state.stopping = true;
                return self.player.stop();
            }
            _ => {}
        }
        ensure!(
            self.state.generation == generation,
            "连接已改变或配置已切换，请刷新后重试"
        );
        if let Command::Preferences(prefs) = command {
            let mut next = self.state.preferences.clone();
            next.set_power(&prefs.power());
            platform::save(&next)?;
            self.state.preferences = next;
            return self.save_current(ProfileUpdate::Power);
        }
        if let Command::Edit { revision, edit } = command {
            return self.edit(revision, edit);
        }
        let mouse = self.mouse.as_ref().context("鼠标未连接")?;
        if self.state.current_profile.is_some()
            || matches!(
                command,
                Command::Apply(Setting::Stages(_) | Setting::Brightness(_)) | Command::EditStages { .. }
            )
        {
            ensure!(
                self.state.board.active == Some(mouse.active_slot()?),
                "板载槽已变化，请刷新后重试"
            );
        }
        let (result, setting) = match command {
            Command::Apply(setting) => {
                if let Setting::Stages(_) = setting {
                    ensure!(
                        Some(mouse.stages()?) == self.state.values.stages,
                        "档位已改变，请刷新后再编辑"
                    );
                }
                let result = mouse.apply(&setting);
                if result.is_ok()
                    && let Setting::Brightness(value) = setting
                {
                    self.lamps.invalidate();
                    let previous = if value == 0 {
                        self.state.values.brightness.unwrap_or_default()
                    } else {
                        value
                    };
                    if previous > 0 && self.state.preferences.last_brightness != previous {
                        self.state.preferences.last_brightness = previous;
                        if let Err(e) = platform::save(&self.state.preferences) {
                            self.refresh()?;
                            return Err(e.context("亮度已写入，未能保存开灯亮度"));
                        }
                    }
                }
                (result, Some(setting))
            }
            Command::EditStages { expected, edit } => {
                let actual = mouse.stages()?;
                self.state.values.stages = Some(actual.clone());
                ensure!(actual == expected, "档位已经改变，请刷新后再编辑");
                let mut prefs = self.state.preferences.clone();
                let next = actual.edited(edit, &mut prefs.disabled_stages)?;
                prefs.validate()?;
                let changed = actual != next;
                let setting = Setting::Stages(next);
                let result = mouse.apply(&setting);
                if result.is_ok() && prefs != self.state.preferences {
                    self.state.preferences = prefs;
                    if let Err(e) = platform::save(&self.state.preferences) {
                        self.refresh()?;
                        return Err(e.context("档位已写入，停用列表未保存"));
                    }
                }
                (result, changed.then_some(setting))
            }
            Command::Lights(lights) => {
                self.lamps.apply(mouse, &mut self.state, *lights)?;
                return self.save_current(ProfileUpdate::Lighting);
            }
            Command::Preview { index, color } => {
                return self.lamps.preview(mouse, &mut self.state, index, color);
            }
            _ => bail!("命令错误"),
        };
        let result = match (result, setting) {
            (Ok(()), Some(setting)) => self.save_current(ProfileUpdate::Setting(setting)),
            (result, _) => result,
        };
        self.refresh()?;
        result
    }
}

pub fn start(background: bool) -> (mpsc::Sender<Job>, watch::Receiver<Snapshot>, thread::JoinHandle<()>) {
    let (tx, mut rx) = mpsc::channel::<Job>(16);
    let mut initial = Snapshot {
        generation: timestamp() * 100000 + std::process::id() as u64,
        model: MODEL.into(),
        autostart: platform::autostart(),
        ..Default::default()
    };
    match platform::load() {
        Ok(prefs) => initial.preferences = prefs,
        Err(e) => initial.error = Some(format!("读取偏好失败 {e:#}")),
    }
    match platform::load_library() {
        Ok(mut library) => {
            for profile in &mut library.profiles {
                profile.preset.power.get_or_insert_with(|| initial.preferences.power());
            }
            initial.restoring_profile = background && library.manual.is_some();
            initial.library = std::sync::Arc::new(library);
        },
        Err(e) => initial.library_error = Some(format!("读取本地配置失败 {e:#}")),
    }
    let (states, watcher) = watch::channel(initial.clone());
    let handle = thread::spawn(move || {
        let mut device = Device {
            mouse: None,
            state: initial,
            lamps: Lamps::default(),
            player: playback::Player::default(),
            switching: profiles::Switching::default(),
        };
        let mut topology = platform::MOUSE_TOPOLOGY.load(Relaxed);
        let mut idle = 0;
        let mut next_scan = Instant::now();
        let mut next_motion = next_scan;
        let mut next_policy = next_scan;
        let mut next_frame = next_scan;
        let mut next_program = next_scan;
        let mut failures = 0;
        loop {
            let now = Instant::now();
            let serial = platform::MOUSE_TOPOLOGY.load(Relaxed);
            if serial != topology {
                topology = serial;
                device.disconnect(Connection::Missing, None);
                next_scan = now;
            }
            let mut exit = false;
            if let Ok((req, response)) = rx.try_recv() {
                if response.is_closed() {
                    continue;
                }
                exit = matches!(req.command, Command::Shutdown);
                let rescan = matches!(
                    req.command,
                    Command::Refresh | Command::Apply(_) | Command::EditStages { .. }
                );
                let result = device.execute(req.generation, req.command);
                if rescan {
                    next_scan = Instant::now() + device.scan_interval(idle);
                }
                let _ = response.send(Reply::new(
                    req.id,
                    device.state.clone(),
                    result.err().map(|e| format!("{e:#}")),
                ));
            } else if rx.is_closed() {
                break;
            } else if now >= next_scan {
                if let Err(e) = device.poll(platform::idle_secs()) {
                    tracing::debug!("{e:#}")
                }
                next_scan = Instant::now() + device.scan_interval(idle);
            } else if now >= next_policy {
                let current = platform::idle_secs();
                if current < idle && (idle >= 30 || device.mouse.is_none()) {
                    if device.state.idle {
                        if let Err(e) = device.refresh() {
                            tracing::debug!("唤醒后读取失败 {e:#}")
                        }
                        next_scan = Instant::now() + device.scan_interval(current);
                    } else {
                        next_scan = now
                    }
                    next_motion = now;
                    device.lamps.invalidate();
                }
                idle = current;
                device.state.idle = device.mouse.is_some()
                    && idle >= u32::from(device.state.values.sleep_minutes.unwrap_or(5)) * 60;
                next_policy = now + Duration::from_millis(500);
                if !device.state.idle
                    && let Some(m) = &device.mouse
                    && let Err(e) = device.lamps.visibility(m, &mut device.state, idle)
                {
                    device.state.error = Some(format!("熄灯规则失败 {e:#}"));
                    next_policy = now + Duration::from_secs(10);
                }
            } else if now >= next_motion
                && idle < 30
                && (states.receiver_count() > 2 || device.state.board.slots.len() > 1)
                && let Some(m) = &device.mouse
            {
                if device.state.board.slots.len() > 1
                    && let Ok(active) = m.active_slot()
                    && Some(active) != device.state.board.active
                {
                    device.refresh_board();
                    if let Err(e) = device.refresh() {
                        tracing::debug!("板载切换读取失败 {e:#}")
                    }
                } else if states.receiver_count() > 2 {
                    m.motion(&mut device.state.values);
                    if device.state.values.dpi.is_none() && device.state.values.free_spin.is_none()
                    {
                        next_scan = now;
                    }
                }
                next_motion = Instant::now() + Duration::from_secs(2);
            } else if now >= next_frame
                && device.lamps.needs_frame(&device.state)
                && let (Some(m), Some(lights)) = (&device.mouse, &device.state.lighting)
            {
                if let Err(e) = device.lamps.paint(m, lights) {
                    failures += 1;
                    if failures >= 3 {
                        if let Err(err) = device.lamps.restore(m) {
                            tracing::warn!("恢复灯效失败 {err:#}")
                        }
                        device.state.error = Some(format!("灯光已暂停 {e:#}"));
                        device.state.lighting = m.read_lighting().ok();
                        next_scan = now;
                        failures = 0;
                    }
                } else {
                    failures = 0
                }
                next_frame = now + Duration::from_millis(50);
            }
            if background && !exit {
                if now >= next_program {
                    next_program = now + Duration::from_millis(50);
                    device.check_program();
                }
                if let Err(e) = device.check_local_keys() {
                    device.state.error = Some(format!("本地按键执行失败 {e:#}"));
                }
            }
            states.send_if_modified(|state| {
                if *state == device.state {
                    false
                } else {
                    state.clone_from(&device.state);
                    true
                }
            });
            if exit {
                break;
            }
            thread::sleep(Duration::from_millis(
                if background && device.has_macro_keys() {
                    5
                } else if device.lamps.needs_frame(&device.state) {
                    10
                } else {
                    50
                },
            ));
        }
        if let Some(m) = &device.mouse
            && let Err(e) = device.lamps.restore(m)
        {
            tracing::warn!("退出时恢复灯光失败 {e:#}")
        }
    });
    (tx, watcher, handle)
}

#[cfg(test)]
#[path = "tests/worker.rs"]
mod tests;
