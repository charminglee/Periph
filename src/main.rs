#![windows_subsystem = "windows"]
mod desktop;
use std::time::Duration;

use desktop::Center;
use device_core::buttons::Action;
use device_core::profiles::Edit;
use device_core::{Command, Snapshot};
use nyui::gpui::{self, *};
use nyui::windows_shell::instance::{InstanceAcquire, acquire_single_instance, wake_existing};
use nyui::windows_shell::placement::apply_after_open;
use peripheral_center::ipc::Client;
use peripheral_center::launch;
use peripheral_center::platform::window as placement;
use tokio::sync::mpsc;

enum RequestKind {
    Refresh,
    SaveMacro(u32),
    Other,
}

enum Update {
    State(Snapshot),
    Result(Snapshot, Result<String, String>, RequestKind),
    Disconnected(String),
    Quit,
}

fn background() -> (mpsc::Sender<(u64, Command)>, async_channel::Receiver<Update>) {
    let (tx, requests) = mpsc::channel::<(u64, Command)>(8);
    let (out, rx) = async_channel::unbounded();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(sync_agent(requests, out));
    });
    (tx, rx)
}

async fn sync_agent(mut requests: mpsc::Receiver<(u64, Command)>, out: async_channel::Sender<Update>) {
    let mut attempts = 0;
    loop {
        let mut client = match Client::connect().await {
            Ok(c) => c,
            Err(e) => {
                attempts += 1;
                if attempts == 1
                    && let Err(error) = launch::agent()
                {
                    attempts = 12;
                    let reason = format!("{error:#}，请点击刷新重试");
                    let _ = out.send(Update::Disconnected(reason)).await;
                } else if attempts == 12 {
                    let reason = format!("无法连接后台，请点击刷新重试。{e}");
                    let _ = out.send(Update::Disconnected(reason)).await;
                }
                let delay = Duration::from_millis(if attempts >= 12 { 1800 } else { 300 });
                tokio::select! {
                    next = requests.recv() => match next {
                        None => return,
                        Some((_, Command::Refresh)) => attempts = 0,
                        _ => {}
                    },
                    _ = tokio::time::sleep(delay) => {}
                }
                continue;
            },
        };
        if client.state.stopping {
            let _ = out.send(Update::Quit).await;
            return;
        }
        if let Err(e) = client.command(0, Command::Refresh).await {
            let event = Update::Disconnected(format!("后台刷新失败 {e:#}"));
            if out.send(event).await.is_err() {
                return;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
            attempts = 0;
            continue;
        }
        if out.send(Update::State(client.state.clone())).await.is_err() {
            return;
        }
        loop {
            let event = tokio::select! {
                update = client.update() => {
                    if update.is_err() { break; }
                    Update::State(client.state.clone())
                }
                job = requests.recv() => {
                    let Some((generation, command)) = job else { return };
                    let request = match &command {
                        Command::Refresh => RequestKind::Refresh,
                        Command::Edit { edit: Edit::SaveMacro(m), .. } => RequestKind::SaveMacro(m.id),
                        _ => RequestKind::Other,
                    };
                    let message = match &command {
                        Command::Lights(lights) if !lights.native() => "灯光帧已发送",
                        Command::Preferences(_) | Command::Autostart(_) => "偏好设置已保存",
                        Command::Refresh => "已刷新",
                        Command::Edit { edit, .. } => match edit {
                            Edit::Assign { action: Action::Macro(_), .. } => "已绑定本地宏，由托盘后台执行",
                            Edit::Assign { .. } => "已写入按键映射并读回",
                            Edit::SelectSlot(_) => "已切换板载配置",
                            Edit::StoreSlot { .. } | Edit::CreateSlot { .. } => "已写入板载配置并读回",
                            Edit::RemoveSlot(_) => "板载槽位已删除",
                            Edit::Activate(_) => "已切换本地配置",
                            Edit::SaveMacro(_) => "宏已保存到本机",
                            Edit::DeleteMacro(_) => "已删除本地宏",
                            Edit::CleanMacros => "已核对并清理未使用的板载宏副本",
                            Edit::Delete(_) => "已删除本地配置",
                            _ => "本地配置已保存",
                        },
                        _ => "已写入并读回",
                    };
                    let Ok(reply) = client.command(generation, command).await else { break };
                    let result = reply.error.map_or_else(|| Ok(message.to_string()), Err);
                    Update::Result(reply.state, result, request)
                }
            };
            if client.state.stopping {
                let _ = out.send(Update::Quit).await;
                return;
            }
            if out.send(event).await.is_err() {
                return;
            }
        }
        if out.send(Update::Disconnected("后台连接已断开".into())).await.is_err() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
        attempts = 0;
    }
}

fn main() -> std::io::Result<()> {
    const INSTANCE: &str = "Local\\PeripheralCenter.Desktop";
    const TITLE: &str = "外设中心";
    let InstanceAcquire::Primary(_instance) = acquire_single_instance(INSTANCE)? else {
        wake_existing(INSTANCE, Some(TITLE));
        return Ok(());
    };
    gpui::application()
        .with_assets(nyui::CompositeAssets::builtin())
        .run(|cx| {
            nyui::init(desktop::config(), cx).expect("外设中心主题初始化失败");
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
            let restored = placement::load(cx);
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some(TITLE.into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                display_id: restored.display_id,
                window_bounds: Some(restored.bounds),
                window_min_size: Some(placement::MIN_SIZE),
                ..Default::default()
            };
            nyui::open_window(options, cx, move |window, cx| {
                apply_after_open(restored, window, cx);
                window.on_window_should_close(cx, |window, cx| {
                    placement::save(window, cx);
                    true
                });
                let (send, updates) = background();
                cx.new(|cx| Center::new(send, updates, window, cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
    Ok(())
}
