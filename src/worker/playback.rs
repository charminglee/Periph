use std::sync::mpsc::{self, RecvTimeoutError, Sender, TryRecvError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use anyhow::{Result, anyhow, ensure};
use device_core::buttons::Button;
use device_core::macros::{Input, Macro, Playback, Step, parse_sequence};

pub(super) fn local_steps(m: &Macro) -> Result<Vec<Step>> {
    let steps = parse_sequence(&m.sequence)?;
    for &step in &steps {
        if let Step::Down(Input::Key(code)) = step {
            ensure!(
                vendor_razer::virtual_key(code) != 0,
                "本地宏不支持按键 {}",
                Input::Key(code)
            );
        }
    }
    Ok(steps)
}

fn play(
    steps: &[Step],
    mode: Playback,
    mut cancelled: impl FnMut(u16) -> bool,
    mut send: impl FnMut(Step) -> Result<()>,
) -> Result<()> {
    let mut held = Vec::new();
    let mut remaining = match mode {
        Playback::Once => Some(1),
        Playback::Repeat(n) => Some(n),
        Playback::Hold | Playback::Toggle => None,
    };
    let has_delay = steps.iter().any(|step| matches!(step, Step::Wait(_)));
    let result = 'playing: loop {
        for &step in steps {
            if let Step::Wait(ms) = step {
                if cancelled(ms) {
                    break 'playing Ok(());
                }
                continue;
            }
            if cancelled(0) {
                break 'playing Ok(());
            }
            if let Err(error) = send(step) {
                break 'playing Err(error);
            }
            match step {
                Step::Down(input) => held.push(input),
                Step::Up(input) => held.retain(|&key| key != input),
                _ => {},
            }
        }
        if let Some(count) = &mut remaining {
            *count -= 1;
            if *count == 0 {
                break Ok(());
            }
        } else if !has_delay && cancelled(1) {
            break Ok(());
        }
    };
    // 取消可能发生在组合键中途。某一个松键失败也要继续释放其余按键。
    let mut released = Ok(());
    for input in held.into_iter().rev() {
        released = released.and(send(Step::Up(input)));
    }
    result.and(released)
}

struct Running {
    button: Button,
    id:     u32,
    mode:   Playback,
    stop:   Sender<()>,
    thread: JoinHandle<Result<()>>,
}

#[derive(Default)]
pub(super) struct Player {
    down:    Option<Button>,
    running: Option<Running>,
}

impl Player {
    pub(super) fn playing(&self, id: u32) -> bool {
        self.running.as_ref().is_some_and(|running| running.id == id)
    }

    pub(super) fn press(
        &mut self,
        button: Button,
        m: &Macro,
        send: impl FnMut(Step) -> Result<()>+Send+'static,
    ) -> Result<()> {
        if self.down == Some(button) {
            return Ok(());
        }
        let toggle_off = self
            .running
            .as_ref()
            .is_some_and(|r| r.button == button && r.mode == Playback::Toggle);
        self.stop()?;
        self.down = Some(button);
        if toggle_off {
            return Ok(());
        }
        let steps = local_steps(m)?;
        let mode = m.playback;
        let (stop, signal) = mpsc::channel();
        let thread = thread::Builder::new().name("macro".into()).spawn(move || {
            let cancelled = |ms| {
                if ms == 0 {
                    !matches!(signal.try_recv(), Err(TryRecvError::Empty))
                } else {
                    !matches!(
                        signal.recv_timeout(Duration::from_millis(u64::from(ms))),
                        Err(RecvTimeoutError::Timeout)
                    )
                }
            };
            play(&steps, mode, cancelled, send)
        })?;
        self.running = Some(Running {
            button,
            id: m.id,
            mode,
            stop,
            thread,
        });
        Ok(())
    }

    pub(super) fn release(&mut self) -> Result<()> {
        self.down = None;
        if self.running.as_ref().is_some_and(|r| r.mode == Playback::Hold) {
            self.stop()?;
        }
        Ok(())
    }

    pub(super) fn check(&mut self) -> Result<()> {
        if self.running.as_ref().is_some_and(|r| r.thread.is_finished()) {
            self.finish()?;
        }
        Ok(())
    }

    pub(super) fn stop(&mut self) -> Result<()> {
        self.down = None;
        self.finish()
    }

    fn finish(&mut self) -> Result<()> {
        if let Some(running) = self.running.take() {
            let _ = running.stop.send(());
            running.thread.join().map_err(|_| anyhow!("本地宏播放线程异常退出"))??;
        }
        Ok(())
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        if let Err(err) = self.stop() {
            tracing::warn!("停止本地宏失败 {err:#}");
        }
    }
}

#[cfg(test)]
#[path = "../tests/worker/playback.rs"]
mod tests;
