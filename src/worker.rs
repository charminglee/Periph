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

mod lamps;
mod profiles;
use lamps::Lamps;

struct Device {
    mouse: Option<Mouse>,
    state: Snapshot,
    lamps: Lamps,
    switching: profiles::Switching,
}

impl Device {
    fn disconnect(&mut self, status: Connection, error: Option<String>) {
        self.mouse = None;
        if self.state.connection == Connection::Online {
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
            Command::Preferences(mut prefs) => {
                prefs.last_brightness = self.state.preferences.last_brightness;
                prefs
                    .disabled_stages
                    .clone_from(&self.state.preferences.disabled_stages);
                platform::save(&prefs)?;
                self.state.preferences = prefs;
                return Ok(());
            }
            Command::Autostart(on) => {
                platform::set_autostart(on)?;
                self.state.autostart = platform::autostart();
                return Ok(());
            }
            Command::Shutdown => {
                self.state.stopping = true;
                return Ok(());
            }
            _ => {}
        }
        ensure!(
            self.state.generation == generation,
            "连接已改变，请刷新后重试"
        );
        if let Command::Edit { revision, edit } = command {
            return self.edit(revision, edit);
        }
        let mouse = self.mouse.as_ref().context("鼠标未连接")?;
        if matches!(
            command,
            Command::Apply(Setting::Stages(_) | Setting::Brightness(_))
                | Command::EditStages { .. }
        ) {
            ensure!(
                self.state.board.active == Some(mouse.active_slot()?),
                "板载槽已变化，请刷新后重试"
            );
        }
        let result = match command {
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
                result
            }
            Command::EditStages { expected, edit } => {
                let actual = mouse.stages()?;
                self.state.values.stages = Some(actual.clone());
                ensure!(actual == expected, "档位已经改变，请刷新后再编辑");
                let mut prefs = self.state.preferences.clone();
                let next = actual.edited(edit, &mut prefs.disabled_stages)?;
                prefs.validate()?;
                let result = mouse.apply(&Setting::Stages(next));
                if result.is_ok() && prefs != self.state.preferences {
                    self.state.preferences = prefs;
                    if let Err(e) = platform::save(&self.state.preferences) {
                        self.refresh()?;
                        return Err(e.context("档位已写入，停用列表未保存"));
                    }
                }
                result
            }
            Command::Lights(lights) => return self.lamps.apply(mouse, &mut self.state, *lights),
            Command::Preview { index, color } => {
                return self.lamps.preview(mouse, &mut self.state, index, color);
            }
            _ => bail!("命令错误"),
        };
        self.refresh()?;
        result
    }
}

pub fn start(
    background: bool,
) -> (
    mpsc::Sender<Job>,
    watch::Receiver<Snapshot>,
    thread::JoinHandle<()>,
) {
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
        Ok(library) => initial.library = std::sync::Arc::new(library),
        Err(e) => initial.library_error = Some(format!("读取本地配置失败 {e:#}")),
    }
    let (states, watcher) = watch::channel(initial.clone());
    let handle = thread::spawn(move || {
        let mut device = Device {
            mouse: None,
            state: initial,
            lamps: Lamps::default(),
            switching: profiles::Switching::default(),
        };
        let mut topology = platform::TOPOLOGY.load(Relaxed);
        let mut idle = 0;
        let mut next_scan = Instant::now();
        let mut next_motion = next_scan;
        let mut next_policy = next_scan;
        let mut next_frame = next_scan;
        let mut failures = 0;
        loop {
            let now = Instant::now();
            let serial = platform::TOPOLOGY.load(Relaxed);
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
                if background {
                    device.check_program();
                }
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
            if background
                && !exit
                && let Err(e) = device.check_profile_key()
            {
                device.state.error = Some(format!("滚轮模式键切换失败 {e:#}"));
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
                if device.lamps.needs_frame(&device.state) {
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
mod tests {
    use super::*;

    #[test]
    fn disconnect_clears_device_data_and_rejects_stale_writes() {
        let state = Snapshot {
            connection: Connection::Online,
            generation: 7,
            idle: true,
            lights_hidden: true,
            preview_zone: Some(1),
            values: Readings {
                battery: Some(0),
                polling: Some(500),
                ..Default::default()
            },
            lighting: Some(Default::default()),
            ..Default::default()
        };
        let mut d = Device {
            mouse: None,
            state,
            lamps: Lamps::default(),
            switching: profiles::Switching::default(),
        };
        d.disconnect(Connection::Missing, None);
        assert_eq!(d.state.generation, 8);
        assert!(!d.state.idle && !d.state.lights_hidden && d.state.preview_zone.is_none());
        assert!(d.state.lighting.is_none());
        assert_eq!(d.state.values, Readings::default());
        let cmd = Command::Apply(Setting::Polling(125));
        assert!(
            d.execute(7, cmd.clone())
                .unwrap_err()
                .to_string()
                .contains("连接已改变")
        );
        assert!(
            d.execute(8, cmd)
                .unwrap_err()
                .to_string()
                .contains("未连接")
        );
        d.disconnect(Connection::Unresponsive, None);
        assert_eq!(d.state.generation, 8);
    }

    #[test]
    fn shutdown_works_without_a_connected_device() {
        let mut d = Device {
            mouse: None,
            state: Snapshot::default(),
            lamps: Lamps::default(),
            switching: profiles::Switching::default(),
        };
        d.execute(0, Command::Shutdown).unwrap();
        assert!(d.state.stopping);
    }
}
