use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};
use std::{fs, thread};

use anyhow::{Context, Result, bail, ensure};
use device_core::keyboard::{KeyboardCommand, KeyboardSnapshot, KeyboardState, Layer};
use device_core::{Connection, timestamp};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, watch};
use vendor_atk::{Keyboard, RestartTarget, WriteInterrupted};

use crate::ipc::{Job, KeyboardQueue, KeyboardReply};
use crate::{platform, single_instance};

const LOCK: &str = r"Local\Periph.ATK.373B.12AE";
const CONFIG: &str = "keyboard-atk68.json";

#[derive(Serialize, Deserialize)]
struct Names {
    slot_names:  [String; 4],
    macro_names: [String; 8],
}

fn validate_name(name: &str) -> Result<()> {
    ensure!(
        !name.trim().is_empty() && name.chars().count() <= 32 && !name.chars().any(char::is_control),
        "名称须为 1～32 个字符，不能包含控制字符"
    );
    Ok(())
}

impl Names {
    fn load(path: &std::path::Path) -> Result<Option<Self>> {
        match path.metadata() {
            Ok(info) => ensure!(info.len() <= 16 * 1024, "键盘名称文件过大"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        }
        let names: Self = serde_json::from_slice(&fs::read(path)?)?;
        for name in names.slot_names.iter().chain(&names.macro_names) {
            validate_name(name)?;
        }
        Ok(Some(names))
    }
}

#[derive(Default)]
struct Device {
    keyboard:    Option<Keyboard>,
    state:       KeyboardSnapshot,
    names_error: Option<String>,
    topology:    u64,
}

impl Device {
    fn names(&self) -> Result<Names> {
        if let Some(reason) = &self.names_error {
            bail!("{reason}")
        }
        Ok(Names {
            slot_names:  self.state.slot_names.clone(),
            macro_names: self.state.macro_names.clone(),
        })
    }

    fn load_names(&mut self) {
        match platform::settings_path(CONFIG).and_then(|path| Names::load(&path)) {
            Ok(Some(names)) => {
                self.state.slot_names = names.slot_names;
                self.state.macro_names = names.macro_names;
                self.names_error = None;
            },
            Ok(None) => self.names_error = None,
            Err(e) => self.names_error = Some(format!("读取 {CONFIG} 失败，已保护原文件。{e:#}")),
        }
        self.state.error = self.names_error.clone();
    }

    fn disconnect(&mut self, error: Option<String>) {
        self.keyboard = None;
        self.state.connection = if error.is_some() {
            Connection::Unresponsive
        } else {
            Connection::Missing
        };
        self.state.error = error.or_else(|| self.names_error.clone());
        self.state.firmware = None;
        self.state.slave_firmware = Default::default();
        self.state.data = None;
        self.state.lights_hidden = false;
    }

    fn read(&mut self, full: bool) -> Result<()> {
        if self.keyboard.is_none() {
            self.keyboard = Keyboard::connect()?;
        }
        let Some(kbd) = &self.keyboard else {
            self.disconnect(None);
            return Ok(());
        };
        let slot = kbd.active_slot()?;
        let params = kbd.params()?;
        if !full
            && let Some(data) = self.state.data.as_mut()
            && data.active_slot == slot
        {
            ensure!(kbd.active_slot()? == slot, "读取期间板载配置已切换，请重新刷新");
            data.params = params;
            return Ok(());
        }
        let data = KeyboardState {
            active_slot: slot,
            params,
            actuation: kbd.actuation()?,
            lighting: kbd.lighting()?,
            base: kbd.keymap(Layer::Base)?,
            function: kbd.keymap(Layer::Fn)?,
            macros: kbd.macros()?,
        };
        ensure!(kbd.active_slot()? == slot, "读取期间板载配置已切换，请重新刷新");
        self.state.data = Some(data);
        self.state.firmware = Some(kbd.firmware.clone());
        self.state.slave_firmware = kbd.slave_firmware.clone();
        self.state.connection = Connection::Online;
        self.state.error = self.names_error.clone();
        Ok(())
    }

    fn refresh(&mut self, full: bool) -> Result<()> {
        self.read(full).inspect_err(|e| self.disconnect(Some(format!("{e:#}"))))
    }

    fn confirm_switch(
        &mut self,
        target: RestartTarget,
        deadline: Instant,
        mut refresh: impl FnMut(&mut Self) -> Result<()>,
    ) -> Result<()> {
        // 重启可能发生在写入应答前或读回途中。只重新打开接口并查询，不重发设置。
        loop {
            self.keyboard = None;
            thread::sleep(Duration::from_millis(250));
            let serial = platform::KEYBOARD_TOPOLOGY.load(Relaxed);
            let read = refresh(self);
            if read.is_ok()
                && let Some(actual) = &self.state.data
                && serial == platform::KEYBOARD_TOPOLOGY.load(Relaxed)
            {
                // 即使读回的仍是原配置，旧连接排队的编辑也不能继续执行。
                self.state.generation += 1;
                self.topology = serial;
                return target.verify(actual);
            }
            if Instant::now() >= deadline {
                read.context("键盘重启后读取失败，请刷新确认设置")?;
                self.disconnect(None);
                bail!("键盘未能及时重新连接，请检查连接后刷新确认设置");
            }
        }
    }

    fn execute(&mut self, generation: u64, command: KeyboardCommand) -> Result<()> {
        if command == KeyboardCommand::Refresh {
            if self.names_error.is_some() {
                self.load_names();
            }
            return self.refresh(true);
        }
        ensure!(
            generation != 0 && self.state.generation == generation,
            "键盘状态已变化，请刷新后重试"
        );
        let names = match &command {
            KeyboardCommand::SetDisplayOff(true) => bail!("未确认临时熄灯指令，已禁止自动修改板载亮度"),
            KeyboardCommand::SetDisplayOff(false) => return Ok(()),
            KeyboardCommand::RenameSlot { slot, name } => {
                ensure!((1..=4).contains(slot), "板载配置编号须为 1～4");
                validate_name(name)?;
                let mut next = self.names()?;
                next.slot_names[usize::from(*slot - 1)] = name.trim().to_owned();
                Some(next)
            },
            KeyboardCommand::SaveMacro {
                slot, name, sequence, ..
            } => {
                ensure!((1..=8).contains(slot), "宏编号须为 1～8");
                let mut next = self.names()?;
                next.macro_names[usize::from(*slot - 1)] = if sequence.trim().is_empty() {
                    format!("M{slot}")
                } else {
                    validate_name(name)?;
                    name.trim().to_owned()
                };
                Some(next)
            },
            _ => None,
        };
        let local = matches!(command, KeyboardCommand::RenameSlot { .. });
        if !local {
            let kbd = self.keyboard.as_ref().context("键盘未连接，请先刷新")?;
            let data = self.state.data.as_ref().context("键盘数据尚未就绪")?;
            let write = kbd.apply(data, &command);
            if let Some(target) = RestartTarget::for_command(data, &command)
                && write.as_ref().err().is_none_or(|e| e.is::<WriteInterrupted>())
            {
                return self.confirm_switch(target, Instant::now() + Duration::from_secs(6), |device| {
                    device.refresh(true)
                });
            }
            // 跨包操作即使中断，也要把已落盘的部分同步回界面，禁止自动重发。
            let read = self.refresh(true);
            write?;
            read.context("写入后读取键盘失败，请刷新确认实际状态")?;
            ensure!(self.state.data.is_some(), "写入后键盘断开，请重新连接并确认结果");
        }
        if let Some(next) = names {
            platform::save_json(platform::settings_path(CONFIG)?, &next).context(
                if local {
                    "保存板载配置名称失败"
                } else {
                    "板载宏已写入，本机名称保存失败"
                },
            )?;
            self.state.slot_names = next.slot_names;
            self.state.macro_names = next.macro_names;
        }
        Ok(())
    }

    fn publish(&mut self, states: &watch::Sender<KeyboardSnapshot>) {
        states.send_if_modified(|previous| {
            if *previous == self.state {
                return false;
            }
            self.state.generation = previous.generation + 1;
            previous.clone_from(&self.state);
            true
        });
    }
}

pub fn start(background: bool) -> Result<(KeyboardQueue, watch::Receiver<KeyboardSnapshot>, thread::JoinHandle<()>)> {
    let mut lock = single_instance(LOCK)?;
    ensure!(background || lock.is_some(), "ATK 键盘正由其他进程使用，请稍后重试");
    let (queue, mut jobs) = mpsc::channel::<Job<KeyboardCommand, KeyboardSnapshot>>(8);
    let mut device = Device::default();
    device.state.generation = timestamp() * 100000 + u64::from(std::process::id());
    let (states, watcher) = watch::channel(device.state.clone());
    let thread = thread::Builder::new().name("atk-keyboard".into()).spawn(move || {
        while lock.is_none() {
            if jobs.is_closed() {
                return;
            }
            thread::sleep(Duration::from_millis(100));
            match single_instance(LOCK) {
                Ok(guard) => lock = guard,
                Err(e) => {
                    device.disconnect(Some(format!("键盘访问失败 {e:#}")));
                    device.publish(&states);
                    thread::sleep(Duration::from_secs(1));
                },
            }
        }
        let _lock = lock;
        device.load_names();
        device.topology = platform::KEYBOARD_TOPOLOGY.load(Relaxed);
        let mut next = Instant::now();
        loop {
            let serial = platform::KEYBOARD_TOPOLOGY.load(Relaxed);
            if serial != device.topology {
                device.topology = serial;
                device.disconnect(None);
                device.publish(&states);
                next = Instant::now() + Duration::from_millis(300);
            }
            let job = if background {
                match jobs.try_recv() {
                    Ok(job) => Some(job),
                    Err(mpsc::error::TryRecvError::Empty) => None,
                    Err(mpsc::error::TryRecvError::Disconnected) => break,
                }
            } else {
                let Some(job) = jobs.blocking_recv() else { break };
                Some(job)
            };
            if let Some((req, response)) = job {
                if response.is_closed() {
                    continue;
                }
                let result = device.execute(req.generation, req.command);
                device.publish(&states);
                let _ = response.send(KeyboardReply::new(
                    req.id,
                    device.state.clone(),
                    result.err().map(|e| format!("{e:#}")),
                ));
            } else if Instant::now() >= next {
                if !platform::DISPLAY_OFF.load(Relaxed)
                    && let Err(e) = device.refresh(false)
                {
                    tracing::debug!("{e:#}")
                }
                device.publish(&states);
            } else {
                thread::sleep(Duration::from_millis(40));
                continue;
            }
            next = Instant::now()
                + Duration::from_secs(match device.state.connection {
                    Connection::Missing => 15,
                    Connection::Unresponsive => 5,
                    Connection::Online => 2,
                });
        }
    })?;
    Ok((queue, watcher, thread))
}

#[cfg(test)]
#[path = "../tests/worker/keyboard.rs"]
mod tests;
