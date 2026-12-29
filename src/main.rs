#![windows_subsystem = "windows"]
mod desktop;
use desktop::Center;
use device_core::{Command, Snapshot, profiles::Edit};
use gpui_kit::{
    component::{Theme, ThemeMode},
    *,
};
use peripheral_center::{ipc::Client, launch, platform::window as placement, single_instance};
use std::time::Duration;
use tokio::sync::mpsc;
use windows_sys::{Win32::UI::WindowsAndMessaging::*, core::w};

enum Update {
    State(Snapshot),
    Result(Snapshot, Result<String, String>, bool),
    Disconnected(String),
    Quit,
}

fn background() -> (
    mpsc::Sender<(u64, Command)>,
    async_channel::Receiver<Update>,
) {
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
                if attempts == 1 && let Err(error) = launch::agent() {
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
            }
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
                    let refresh = matches!(command, Command::Refresh);
                    let message = match &command {
                        Command::Preview { .. } => "已发送单区预览",
                        Command::Lights(lights) if !lights.native() => "灯光帧已发送",
                        Command::Preferences(_) | Command::Autostart(_) => "偏好设置已保存",
                        Command::Refresh => "已刷新",
                        Command::Edit { edit, .. } => match edit {
                            Edit::Assign { .. } => "已写入按键映射并读回",
                            Edit::SelectSlot(_) => "已切换板载配置",
                            Edit::StoreSlot { .. } | Edit::CreateSlot { .. } => "已写入板载配置并读回",
                            Edit::RemoveSlot(_) => "板载槽位已删除",
                            Edit::Activate(_) => "已切换本地配置",
                            Edit::SaveMacro(_) => "宏已保存在本机，绑定后写入鼠标",
                            Edit::DeleteMacro(_) => "已删除本地宏",
                            Edit::CleanMacros => "已核对并清理未使用的板载宏副本",
                            Edit::Delete(_) => "已删除本地配置",
                            _ => "本地配置已保存",
                        },
                        _ => "已写入并读回",
                    };
                    let Ok(reply) = client.command(generation, command).await else { break };
                    let result = reply.error.map_or_else(|| Ok(message.to_string()), Err);
                    Update::Result(reply.state, result, refresh)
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
        if out
            .send(Update::Disconnected("后台连接已断开".into()))
            .await
            .is_err()
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
        attempts = 0;
    }
}

fn main() {
    let Ok(Some(_instance)) = single_instance("Local\\PeripheralCenter.Desktop") else {
        unsafe {
            let hwnd = FindWindowW(std::ptr::null(), w!("外设中心"));
            if !hwnd.is_null() {
                if IsIconic(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                }
                SetForegroundWindow(hwnd);
            }
        }
        return;
    };
    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
            Theme::change(ThemeMode::Light, None, cx);
            Theme::update(cx, |theme| {
                theme.font_family = "Microsoft YaHei UI".into();
                theme.radius = px(7.);
                theme.colors.primary = rgb(desktop::ACCENT).into();
                theme.colors.primary_hover = rgb(0x087462).into();
                theme.colors.primary_active = rgb(0x095949).into();
                theme.colors.ring = rgb(0x4ca793).into();
                theme.colors.button_primary = theme.colors.primary;
                theme.colors.button_primary_hover = theme.colors.primary_hover;
                theme.colors.button_primary_active = theme.colors.primary_active;
                theme.colors.slider_bar = theme.colors.primary;
            });
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
            let saved = placement::load(cx);
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("外设中心".into()),
                    ..Default::default()
                }),
                display_id: saved.as_ref().map(|state| state.display_id),
                window_bounds: Some(WindowBounds::Windowed(saved.as_ref().map_or_else(
                    || Bounds::centered(None, size(px(1040.), px(732.)), cx),
                    |state| state.bounds,
                ))),
                window_min_size: Some(placement::MIN_SIZE),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                if let Some(state) = saved {
                    state.restore(window, cx);
                }
                window.on_window_should_close(cx, |window, cx| {
                    placement::save(window, cx);
                    true
                });
                cx.new(|cx| Center::new(window, cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
