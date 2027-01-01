#[path = "periph-cli/gamepad.rs"]
mod gamepad;
#[path = "periph-cli/keyboard.rs"]
mod keyboard;

use anyhow::{Context, Result, bail, ensure};
use device_core::lighting::{Effect, Lighting};
use device_core::{Command, Connection, Dimming, Dpi, Setting, Snapshot, Stages};
use periph::ipc::{Client, Reply, Request};
use periph::{DEVICE_LOCK, single_instance, worker};
use tokio::sync::{mpsc, oneshot};

const HELP: &str = "Periph · 设备诊断
  list | inspect | info | capabilities | board | profiles | macros
  battery [--watch]
  dpi get | dpi set X [Y] | dpi stages | dpi stages ACTIVE X[:Y] ...
  polling get | polling set 125|500|1000
  scroll get | scroll mode tactile|free
  scroll smart|accel on|off | scroll sensitivity|multiplier 1..5
  power get | power sleep 1..15 | power low 5..100
  light get | light brightness 0..100 | light dim off|0|25|50
  light static RRGGBB | light spectrum
  light preview 0..11 RRGGBB  （需后台，0 为滚轮）
  light preset static|spectrum|breathing|wave|tide|reactive|fire|starlight|audio
  agent status | agent quit
  pad list | pad inspect | pad test [秒数]  （只读手柄检测）

ATK VELOTA NOTHING 68 · 写入作用于当前板载配置
  kbd inspect | kbd info | kbd params get
  kbd params set win_lock|anti_mistouch|ai_match on|off
  kbd params set nkro 6|auto|all | kbd params set polling 1000|2000|4000|8000
  kbd params set sleep off|1|3|5|10|30  （分钟）
  kbd slot list | kbd slot select 1..4 | kbd slot rename 1..4 NAME
  kbd actuation get [KEY] | kbd actuation reset
  kbd actuation set KEYS [--travel 1.50] [--rt on|off] [--down 0.15] [--up 0.15]
  kbd actuation deadzone --top 0.16 --bottom 0.16  （单位 mm，最多三位小数）
  kbd light get | kbd light modes | kbd light custom KEYS RRGGBB
  kbd light backlight|logo OPTIONS | kbd light ambient ALL|BR|BL|R|L|TL|TR OPTIONS
    OPTIONS  [--mode ID] [--brightness 0..100] [--speed 0..100] [--color RRGGBB] [--colorful on|off]
    KEYS     W,A,S,D 或 WASD 或 ALL，逗号键用 COMMA
  kbd keymap get base|fn | kbd keymap set base|fn KEY ACTION | kbd keymap reset base|fn [KEY]
  kbd macro list | kbd macro get M1..M8 | kbd macro clear M1..M8
  kbd macro set M1..M8 MODE COUNT \"Ctrl+C 50ms Ctrl+V\" [NAME]
    MODE     1 松开停止 / 2 松开后完成本轮 / 3 再按停止 / 4 再按后完成本轮 / 5 重新触发 / 6 不停止
    COUNT    1..249";

fn switch(value: &str) -> Result<bool> {
    match value {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => bail!("仅接受 on 或 off"),
    }
}

fn change(args: &[&str]) -> Result<Command> {
    let setting = match args {
        ["dpi", "set", x] => Setting::Dpi(Dpi {
            x: x.parse()?,
            y: x.parse()?,
        }),
        ["dpi", "set", x, y] => Setting::Dpi(Dpi {
            x: x.parse()?,
            y: y.parse()?,
        }),
        ["dpi", "stages", active, values @ ..] => {
            let values = values
                .iter()
                .map(|s| {
                    let (x, y) = s.split_once(':').unwrap_or((s, s));
                    Ok(Dpi {
                        x: x.parse()?,
                        y: y.parse()?,
                    })
                })
                .collect::<Result<_>>()?;
            Setting::Stages(Stages {
                active: active.parse::<usize>()?.checked_sub(1).context("档位从 1 开始")?,
                values,
            })
        },
        ["polling", "set", hz] => Setting::Polling(hz.parse()?),
        ["scroll", "mode", "free"] => Setting::FreeSpin(true),
        ["scroll", "mode", "tactile"] => Setting::FreeSpin(false),
        ["scroll", "smart", v] => Setting::Smart(switch(v)?),
        ["scroll", "accel", v] => Setting::Acceleration(switch(v)?),
        ["scroll", "sensitivity", v] => Setting::SmartLevel(v.parse()?),
        ["scroll", "multiplier", v] => Setting::AccelerationLevel(v.parse()?),
        ["power", "sleep", v] => Setting::Sleep(v.parse()?),
        ["power", "low", v] => Setting::LowPower(v.parse()?),
        ["light", "brightness", v] => Setting::Brightness(v.parse()?),
        ["light", "dim", v] => Setting::Dimming(match *v {
            "off" => Dimming::Off,
            "0" => Dimming::Dark,
            "25" => Dimming::Quarter,
            "50" => Dimming::Half,
            _ => bail!("{HELP}"),
        }),
        ["light", "preview", index, value] => {
            ensure!(value.len() == 6, "颜色格式为 RRGGBB");
            let [_, r, g, b] = u32::from_str_radix(value, 16)?.to_be_bytes();
            let index: usize = index.parse()?;
            ensure!(index < 12, "灯区序号应为 0～11");
            return Ok(Command::Preview {
                index,
                color: [r, g, b],
            });
        },
        ["light", "static", _] | ["light", "spectrum"] | ["light", "preset", _] => {
            let mut lights = Lighting::default();
            let mut zone = lights.zones[0];
            if args[1] == "static" {
                ensure!(args[2].len() == 6, "颜色格式为 RRGGBB");
                zone.color = u32::from_str_radix(args[2], 16)?;
            } else {
                zone.effect = match args.last().copied() {
                    Some("static") => Effect::Static,
                    Some("spectrum") => Effect::Spectrum,
                    Some("breathing") => Effect::Breathing,
                    Some("wave") => Effect::Wave,
                    Some("tide") => Effect::Tide,
                    Some("reactive") => Effect::Reactive,
                    Some("fire") => Effect::Fire,
                    Some("starlight") => Effect::Starlight,
                    Some("audio") => Effect::Audio,
                    _ => bail!("{HELP}"),
                };
            }
            lights.zones.fill(zone);
            return Ok(Command::Lights(Box::new(lights)));
        },
        _ => bail!("{HELP}"),
    };
    Ok(Command::Apply(setting))
}

fn checked<S>(reply: Reply<S>) -> Result<S> {
    if let Some(error) = reply.error {
        bail!("{error}")
    }
    Ok(reply.state)
}

async fn request(
    client: Option<&mut Client>,
    tx: Option<&mpsc::Sender<periph::ipc::Job>>,
    generation: u64,
    cmd: Command,
) -> Result<Reply> {
    if let Some(client) = client {
        return client.command(generation, cmd).await;
    }
    let (reply, rx) = oneshot::channel();
    tx.context("设备队列未启动")?
        .send((Request::new(1, generation, cmd), reply))
        .await?;
    Ok(rx.await?)
}

fn show(state: &Snapshot, args: &[&str]) -> Result<()> {
    let v = &state.values;
    if args == ["capabilities"] {
        let data = serde_json::json!({
            "battery":v.battery.is_some(),"charging":v.charging.is_some(),
            "dpi":v.dpi.map(|_|[100,35000]),"stages":v.stages.as_ref().map(|_|[1,5]),
            "polling":v.polling.map(|_|[125,500,1000]),"scroll_mode":v.free_spin.is_some(),
            "smart":v.smart.is_some(),"acceleration":v.acceleration.is_some(),
            "smart_level":v.smart_level.map(|_|[1,5]),"acceleration_level":v.acceleration_level.map(|_|[1,5]),
            "brightness":v.brightness.map(|_|[0,100]),"zones":v.brightness.map(|_|12),
            "dimming":v.dimming.as_ref().map(|_|[0,25,50]),
            "sleep_minutes":v.sleep_minutes.map(|_|[1,15]),"low_power":v.low_power.map(|_|[5,100,5]),
            "buttons":state.board.bindings.len(),"slots":state.board.slots,"macro_space":state.board.macro_space
        });
        println!("{}", serde_json::to_string_pretty(&data)?);
        return Ok(());
    }
    match args {
        ["list"] => {
            println!("{} · HyperSpeed 2.4 GHz · {:?}", state.model, state.connection);
            keyboard::list();
        },
        ["battery", ..] => println!(
            "{:?}  {}  {}  {}",
            state.connection,
            v.battery.map_or("—".into(), |p| format!("{p}%")),
            match v.charging {
                Some(true) => "充电中",
                Some(false) => "未充电",
                None => "未知",
            },
            v.updated.map_or("—".into(), |t| t.to_string())
        ),
        ["scroll", "get"] => println!(
            "{}",
            serde_json::json!({
                "free_spin": v.free_spin, "smart": v.smart, "smart_level": v.smart_level,
                "acceleration": v.acceleration, "acceleration_level": v.acceleration_level
            })
        ),
        ["power", "get"] => println!(
            "{}",
            serde_json::json!({"sleep_minutes":v.sleep_minutes,"low_power":v.low_power})
        ),
        ["light", "get"] => println!(
            "{}",
            serde_json::json!({
                "brightness": v.brightness, "dimming": v.dimming, "lights_hidden": state.lights_hidden,
                "preview_zone": state.preview_zone, "lighting": state.lighting
            })
        ),
        ["dpi", "get"] => println!("{} DPI", v.dpi.context("无法读取 DPI")?),
        ["dpi", "stages"] => println!("{}", serde_json::to_string_pretty(&v.stages)?),
        ["polling", "get"] => println!("{} Hz", v.polling.context("无法读取轮询率")?),
        ["board"] => println!("{}", serde_json::to_string_pretty(&state.board)?),
        ["profiles"] => println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "manual":state.library.manual,"current":state.current_profile,
                "automatic":state.library.has_programs(),
                "profiles":state.library.profiles.iter().map(|p|serde_json::json!({"id":p.id,"name":p.name,"programs":p.programs})).collect::<Vec<_>>(),
                "error":state.library_error
            }))?
        ),
        ["macros"] => println!(
            "{}",
            serde_json::to_string_pretty(
                &state
                    .library
                    .macros
                    .iter()
                    .map(|m| serde_json::json!({"id":m.id,"name":m.name,"playback":m.playback}))
                    .collect::<Vec<_>>()
            )?
        ),
        _ => {
            let mut info = serde_json::to_value(state)?;
            if let Some(fields) = info.as_object_mut() {
                fields.remove("library");
            }
            println!("{}", serde_json::to_string_pretty(&info)?)
        },
    }
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let input: Vec<_> = std::env::args().skip(1).collect();
    let args: Vec<_> = input.iter().map(String::as_str).collect();
    match args.as_slice() {
        [] | ["help" | "--help" | "-h"] | ["kbd"] | ["kbd", "help" | "--help" | "-h"] => {
            println!("{HELP}");
            return Ok(());
        },
        ["kbd", rest @ ..] => return keyboard::run(rest).await,
        ["pad", rest @ ..] => return gamepad::run(rest).await,
        ["inspect"] => {
            let interfaces = vendor_razer::inspect()?;
            println!("1532:00D7 · {} 个集合", interfaces.len());
            for i in interfaces {
                println!(
                    "MI_{:02} {:04X}/{:04X} Feature={:?} {}",
                    i.number,
                    i.page,
                    i.usage,
                    i.feature,
                    if i.control() { "控制接口" } else { "" }
                );
            }
            return Ok(());
        },
        _ => {},
    }
    let mut client = Client::connect().await.ok();
    if matches!(args.as_slice(), ["profiles" | "macros"]) {
        let state = if let Some(c) = client {
            c.state
        } else {
            Snapshot {
                library: periph::platform::load_library()?.into(),
                ..Default::default()
            }
        };
        if let Some(e) = &state.library_error {
            bail!("{e}")
        }
        return show(&state, &args);
    }
    if args == ["agent", "status"] {
        let client = client.context("后台未运行")?;
        return show(&client.state, &args);
    }
    if args == ["agent", "quit"] {
        checked(
            client
                .as_mut()
                .context("后台未运行")?
                .command(0, Command::Shutdown)
                .await?,
        )?;
        return Ok(());
    }
    let write = match args.as_slice() {
        ["list" | "info" | "capabilities" | "battery" | "board"]
        | ["battery", "--watch"]
        | ["dpi" | "scroll" | "power" | "light" | "polling", "get"]
        | ["dpi", "stages"] => None,
        other => Some(change(other)?),
    };
    let watch = args == ["battery", "--watch"];
    let mut lock = None;
    let mut direct = None;
    if client.is_none() {
        ensure!(
            !matches!(&write, Some(Command::Preview { .. }))
                && !matches!(&write,Some(Command::Lights(lights)) if !lights.native()),
            "此灯效需要后台，请先启动 Periph"
        );
        lock = Some(single_instance(DEVICE_LOCK)?.context("设备正由另一个进程管理")?);
        direct = Some(worker::start(false));
    }
    let tx = direct.as_ref().map(|(queue, _, _)| queue);
    let reply = request(client.as_mut(), tx, 0, Command::Refresh).await?;
    let mut state = if let Some(cmd) = write {
        let previous = checked(reply)?;
        ensure!(previous.connection == Connection::Online, "鼠标离线");
        checked(request(client.as_mut(), tx, previous.generation, cmd).await?)?
    } else {
        reply.state
    };
    show(&state, &args)?;
    if args == ["list"]
        && let Err(e) = gamepad::run(&["list"]).await
    {
        eprintln!("手柄列表不可用 {e:#}");
    }
    if watch {
        loop {
            let next = if let Some(client) = &mut client {
                client.update().await?;
                client.state.clone()
            } else {
                let events = &mut direct.as_mut().context("设备队列未启动")?.1;
                events.changed().await?;
                events.borrow_and_update().clone()
            };
            if next.stopping {
                break;
            }
            if next.values.updated != state.values.updated || next.connection != state.connection {
                show(&next, &args)?;
            }
            state = next;
        }
    }
    if let Some((tx, _, handle)) = direct {
        drop(tx);
        let _ = handle.join();
    }
    drop(lock);
    Ok(())
}

#[cfg(test)]
#[path = "../tests/bin/periph-cli.rs"]
mod tests;
