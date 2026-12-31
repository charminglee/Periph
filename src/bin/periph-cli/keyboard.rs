use std::collections::BTreeMap;

use anyhow::{Context, Result, bail, ensure};
use device_core::Connection;
use device_core::keyboard::{KeyboardCommand, KeyboardSnapshot, Layer, LightZone, MacroMode, Rollover};
use periph::ipc::KeyboardClient;
use serde_json::{Value, json};
use vendor_atk::layout::KEYS;
use vendor_atk::lighting::{AMBIENT, backlight_mode, zone_mode};
use vendor_atk::macros::{MAX_COUNT, parse_sequence};

use super::{HELP, checked, switch};

pub(super) fn list() {
    match vendor_atk::inspect() {
        Ok(interfaces) if interfaces.iter().any(|i| i.control()) => {
            println!("{} · USB · Online", vendor_atk::MODEL)
        },
        Ok(interfaces) if interfaces.is_empty() => println!("{} · USB · Missing", vendor_atk::MODEL),
        Ok(_) => println!("{} · USB · 未找到控制接口", vendor_atk::MODEL),
        Err(error) => eprintln!("枚举 ATK 键盘失败 {error:#}"),
    }
}

#[derive(Debug)]
enum KeyboardQuery {
    Info,
    Params,
    Slots,
    Actuation(Option<&'static str>),
    Lighting,
    Keymap(Layer),
    Macros,
    Macro(u8),
}

impl KeyboardQuery {
    fn result(&self, state: &KeyboardSnapshot) -> Result<Value> {
        let data = state.data.as_ref().context("未取得键盘配置")?;
        Ok(match *self {
            Self::Info => json!({
                "model": vendor_atk::MODEL, "firmware": state.firmware,
                "slave_firmware": state.slave_firmware, "active_slot": data.active_slot, "params": data.params,
                "display_off": state.display_off, "lights_hidden": state.lights_hidden
            }),
            Self::Params => json!(data.params),
            Self::Slots => json!({"active_slot": data.active_slot, "slots": [1, 2, 3, 4], "names": state.slot_names}),
            Self::Actuation(key) => {
                let mut actuation = data.actuation.clone();
                if let Some(key) = key {
                    actuation.keys.retain(|name, _| name == key);
                    ensure!(!actuation.keys.is_empty(), "缺少按键 {key} 的触发数据");
                }
                json!(actuation)
            },
            Self::Lighting => json!(data.lighting),
            Self::Keymap(Layer::Base) => json!(data.base),
            Self::Keymap(Layer::Fn) => json!(data.function),
            Self::Macros => json!(
                data.macros
                    .iter()
                    .zip(&state.macro_names)
                    .map(|(m, name)| json!({
                        "slot": m.slot, "name": name, "mode": m.mode, "count": m.count, "steps": m.steps.len()
                    }))
                    .collect::<Vec<_>>()
            ),
            Self::Macro(slot) => {
                let i = usize::from(slot - 1);
                let mut item = json!(data.macros.get(i).context("宏槽读取不完整")?);
                item["name"] = json!(state.macro_names[i]);
                item
            },
        })
    }
}

fn physical_key(name: &str) -> Result<&'static str> {
    let name = if name.eq_ignore_ascii_case("comma") { "," } else { name };
    KEYS.iter()
        .find(|key| key.name.eq_ignore_ascii_case(name))
        .map(|key| key.name)
        .with_context(|| format!("未知物理键 {name}"))
}

fn physical_keys(text: &str) -> Result<Vec<&'static str>> {
    if text.eq_ignore_ascii_case("all") {
        return Ok(KEYS.iter().map(|key| key.name).collect());
    }
    if text.eq_ignore_ascii_case("wasd") {
        return Ok(vec!["W", "A", "S", "D"]);
    }
    if text == "," {
        return Ok(vec![","]);
    }
    let mut keys = Vec::new();
    for name in text.split(',') {
        let key = physical_key(name.trim())?;
        ensure!(!keys.contains(&key), "重复物理键 {key}");
        keys.push(key);
    }
    Ok(keys)
}

fn macro_slot(value: &str) -> Result<u8> {
    let [b'M' | b'm', n @ b'1'..=b'8'] = value.as_bytes() else {
        bail!("宏槽应为 M1～M8");
    };
    Ok(n - b'0')
}

fn layer(value: &str) -> Result<Layer> {
    match value {
        "base" => Ok(Layer::Base),
        "fn" => Ok(Layer::Fn),
        _ => bail!("键盘层应为 base 或 fn"),
    }
}

fn micrometers(value: &str) -> Result<u16> {
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    ensure!(
        (!whole.is_empty() || !fraction.is_empty())
            && fraction.len() <= 3
            && whole.bytes().chain(fraction.bytes()).all(|b| b.is_ascii_digit()),
        "请输入非负毫米数，最多三位小数"
    );
    format!("{whole}{fraction:0<3}").parse().context("毫米数过大")
}

fn color(value: &str) -> Result<[u8; 3]> {
    let value = value.strip_prefix('#').unwrap_or(value);
    ensure!(
        value.len() == 6 && value.bytes().all(|c| c.is_ascii_hexdigit()),
        "颜色格式为 RRGGBB"
    );
    let [_, r, g, b] = u32::from_str_radix(value, 16)?.to_be_bytes();
    Ok([r, g, b])
}

fn options<'a>(args: &[&'a str], allowed: &[&str]) -> Result<BTreeMap<&'a str, &'a str>> {
    ensure!(!args.is_empty() && args.len().is_multiple_of(2), "请提供选项及对应值");
    let mut options = BTreeMap::new();
    for &[key, value] in args.as_chunks::<2>().0 {
        ensure!(allowed.contains(&key), "不支持选项 {key}");
        ensure!(options.insert(key, value).is_none(), "重复选项 {key}");
    }
    Ok(options)
}

#[derive(Debug)]
enum Parameter {
    WinLock(bool),
    AntiMistouch(bool),
    AiMatch(bool),
    Nkro(Rollover),
    Polling(u16),
    Sleep(Option<u8>),
}

impl Parameter {
    fn parse(name: &str, value: &str) -> Result<Self> {
        Ok(match name {
            "win_lock" => Self::WinLock(switch(value)?),
            "anti_mistouch" => Self::AntiMistouch(switch(value)?),
            "ai_match" => Self::AiMatch(switch(value)?),
            "nkro" => Self::Nkro(match value {
                "6" => Rollover::SixKeys,
                "auto" => Rollover::Auto,
                "all" => Rollover::AllKeys,
                _ => bail!("无冲模式应为 6、auto 或 all"),
            }),
            "polling" => {
                let rate = value.parse()?;
                ensure!(
                    matches!(rate, 1000 | 2000 | 4000 | 8000),
                    "轮询率应为 1000、2000、4000 或 8000 Hz"
                );
                Self::Polling(rate)
            },
            "sleep" if matches!(value, "off" | "0") => Self::Sleep(None),
            "sleep" => {
                let minutes = value.parse()?;
                ensure!(
                    matches!(minutes, 1 | 3 | 5 | 10 | 30),
                    "休眠应为 off、1、3、5、10 或 30 分钟"
                );
                Self::Sleep(Some(minutes))
            },
            _ => bail!("未知键盘参数 {name}"),
        })
    }
}

#[derive(Debug)]
enum Edit {
    Command(KeyboardCommand),
    Param(Parameter),
    Actuation {
        keys:   Vec<&'static str>,
        travel: Option<u16>,
        rt:     Option<bool>,
        down:   Option<u16>,
        up:     Option<u16>,
    },
    Deadzone {
        top:    u16,
        bottom: u16,
    },
    Light {
        zone:       LightZone,
        mode:       Option<u8>,
        brightness: Option<u8>,
        speed:      Option<u8>,
        rgb:        Option<[u8; 3]>,
        colorful:   Option<bool>,
    },
    Macro {
        slot:     u8,
        mode:     MacroMode,
        count:    u8,
        sequence: String,
        name:     Option<String>,
    },
}

impl Edit {
    fn light(zone: LightZone, args: &[&str]) -> Result<Self> {
        let flags = options(args, &["--mode", "--brightness", "--speed", "--color", "--colorful"])?;
        let mode = flags.get("--mode").map(|v| v.parse()).transpose()?;
        if let Some(id) = mode {
            let modes = if zone == LightZone::Backlight {
                backlight_mode
            } else {
                zone_mode
            };
            ensure!(modes(id).is_some(), "未知灯光模式 {id}");
        }
        let percent = |value: &&str| -> Result<u8> {
            let n = value.parse()?;
            ensure!(n <= 100, "灯效亮度与速度应为 0～100");
            Ok(n)
        };
        Ok(Self::Light {
            zone,
            mode,
            brightness: flags.get("--brightness").map(percent).transpose()?,
            speed: flags.get("--speed").map(percent).transpose()?,
            rgb: flags.get("--color").map(|v| color(v)).transpose()?,
            colorful: flags.get("--colorful").map(|v| switch(v)).transpose()?,
        })
    }

    fn command(self, state: &KeyboardSnapshot) -> Result<KeyboardCommand> {
        ensure!(state.connection == Connection::Online, "键盘离线");
        let data = state.data.as_ref().context("未取得键盘配置")?;
        Ok(match self {
            Self::Command(cmd) => cmd,
            Self::Param(setting) => {
                let mut params = data.params;
                match setting {
                    Parameter::WinLock(value) => params.win_lock = value,
                    Parameter::AntiMistouch(value) => params.anti_mistouch = value,
                    Parameter::AiMatch(value) => params.ai_match = value,
                    Parameter::Nkro(value) => params.nkro = value,
                    Parameter::Polling(value) => params.polling_hz = value,
                    Parameter::Sleep(value) => params.sleep_minutes = value,
                }
                KeyboardCommand::SetParams(params)
            },
            Self::Actuation {
                keys,
                travel,
                rt,
                down,
                up,
            } => {
                let mut actuation = data.actuation.clone();
                for key in keys {
                    let current = actuation
                        .keys
                        .get_mut(key)
                        .with_context(|| format!("缺少按键 {key} 的触发数据"))?;
                    current.travel_um = travel.unwrap_or(current.travel_um);
                    current.rt = rt.unwrap_or(current.rt);
                    current.down_um = down.unwrap_or(current.down_um);
                    current.up_um = up.unwrap_or(current.up_um);
                }
                KeyboardCommand::SetActuation(actuation)
            },
            Self::Deadzone { top, bottom } => {
                let mut actuation = data.actuation.clone();
                actuation.top_deadzone_um = top;
                actuation.bottom_deadzone_um = bottom;
                KeyboardCommand::SetActuation(actuation)
            },
            Self::Light {
                zone,
                mode,
                brightness,
                speed,
                rgb,
                colorful,
            } => {
                let lights = &data.lighting;
                let mut light = match zone {
                    LightZone::Backlight => &lights.backlight,
                    LightZone::Logo => &lights.logo,
                    LightZone::Ambient(id) => lights.ambient.get(AMBIENT[usize::from(id)]).context("缺少环绕灯区")?,
                    LightZone::AllAmbient => {
                        let first = lights.ambient.values().next().context("缺少环绕灯区")?;
                        ensure!(
                            lights.ambient.values().all(|light| light == first)
                                || matches!(
                                    (mode, brightness, speed, rgb, colorful),
                                    (Some(_), Some(_), Some(_), Some(_), Some(_))
                                ),
                            "各环绕灯区设置不同，请指定单个灯区，或提供全部五个选项"
                        );
                        first
                    },
                }
                .clone();
                light.mode = mode.unwrap_or(light.mode);
                light.brightness_percent = brightness.unwrap_or(light.brightness_percent);
                light.speed_percent = speed.unwrap_or(light.speed_percent);
                light.colorful = colorful.unwrap_or(light.colorful);
                light.rgb = rgb.unwrap_or(light.rgb);
                KeyboardCommand::SetLight { zone, light }
            },
            Self::Macro {
                slot,
                mode,
                count,
                sequence,
                name,
            } => KeyboardCommand::SaveMacro {
                slot,
                name: name.unwrap_or_else(|| state.macro_names[usize::from(slot - 1)].clone()),
                mode,
                count,
                sequence,
            },
        })
    }
}

fn parse(args: &[&str]) -> Result<(KeyboardQuery, Option<Edit>)> {
    use KeyboardQuery::*;

    let (query, edit) = match args {
        ["info"] => return Ok((Info, None)),
        ["params", "get"] => return Ok((Params, None)),
        ["slot", "list"] => return Ok((Slots, None)),
        ["actuation", "get"] => return Ok((Actuation(None), None)),
        ["actuation", "get", key] => return Ok((Actuation(Some(physical_key(key)?)), None)),
        ["light", "get"] => return Ok((Lighting, None)),
        ["keymap", "get", target] => return Ok((Keymap(layer(target)?), None)),
        ["macro", "list"] => return Ok((Macros, None)),
        ["macro", "get", slot] => return Ok((Macro(macro_slot(slot)?), None)),
        ["params", "set", name, value] => (Params, Edit::Param(Parameter::parse(name, value)?)),
        ["slot", "select", index] | ["slot", "rename", index, _] => {
            let slot = index.parse()?;
            ensure!((1..=4).contains(&slot), "板载配置应为 1～4");
            let cmd = if let Some(name) = args.get(3) {
                ensure!(!name.trim().is_empty(), "配置名不能为空");
                KeyboardCommand::RenameSlot {
                    slot,
                    name: name.trim().into(),
                }
            } else {
                KeyboardCommand::SelectSlot(slot)
            };
            (Slots, Edit::Command(cmd))
        },
        ["actuation", "set", keys, args @ ..] => {
            let flags = options(args, &["--travel", "--rt", "--down", "--up"])?;
            let distance = |key| flags.get(key).map(|v| micrometers(v)).transpose();
            (
                Actuation(None),
                Edit::Actuation {
                    keys:   physical_keys(keys)?,
                    travel: distance("--travel")?,
                    rt:     flags.get("--rt").map(|v| switch(v)).transpose()?,
                    down:   distance("--down")?,
                    up:     distance("--up")?,
                },
            )
        },
        ["actuation", "deadzone", args @ ..] => {
            let flags = options(args, &["--top", "--bottom"])?;
            (
                Actuation(None),
                Edit::Deadzone {
                    top:    micrometers(flags.get("--top").context("缺少 --top")?)?,
                    bottom: micrometers(flags.get("--bottom").context("缺少 --bottom")?)?,
                },
            )
        },
        ["actuation", "reset"] => (Actuation(None), Edit::Command(KeyboardCommand::ResetActuation)),
        ["light", "backlight", args @ ..] => (Lighting, Edit::light(LightZone::Backlight, args)?),
        ["light", "logo", args @ ..] => (Lighting, Edit::light(LightZone::Logo, args)?),
        ["light", "ambient", name, args @ ..] => {
            let zone = if name.eq_ignore_ascii_case("all") {
                LightZone::AllAmbient
            } else {
                let id = AMBIENT
                    .iter()
                    .position(|v| v.eq_ignore_ascii_case(name))
                    .context("未知环绕灯区")?;
                LightZone::Ambient(id as u8)
            };
            (Lighting, Edit::light(zone, args)?)
        },
        ["light", "custom", keys, rgb] => {
            let rgb = color(rgb)?;
            let colors = physical_keys(keys)?.into_iter().map(|key| (key.into(), rgb)).collect();
            (Lighting, Edit::Command(KeyboardCommand::SetCustomKeyColors(colors)))
        },
        ["keymap", "set", target, key, action] => {
            let layer = layer(target)?;
            (
                Keymap(layer),
                Edit::Command(KeyboardCommand::SetKeyBinding {
                    layer,
                    key: physical_key(key)?.into(),
                    raw: vendor_atk::keymap::parse_action(action)?,
                }),
            )
        },
        ["keymap", "reset", target] | ["keymap", "reset", target, _] => {
            let layer = layer(target)?;
            let cmd = match args.get(3) {
                Some(key) => KeyboardCommand::ResetKeyBinding {
                    layer,
                    key: physical_key(key)?.into(),
                },
                None => KeyboardCommand::ResetKeymapLayer(layer),
            };
            (Keymap(layer), Edit::Command(cmd))
        },
        ["macro", "set", slot, mode, count, sequence] | ["macro", "set", slot, mode, count, sequence, _] => {
            let slot = macro_slot(slot)?;
            let mode = match *mode {
                "1" => MacroMode::StopOnRelease,
                "2" => MacroMode::FinishRoundOnRelease,
                "3" => MacroMode::StopOnNextPress,
                "4" => MacroMode::FinishRoundOnNextPress,
                "5" => MacroMode::Retrigger,
                "6" => MacroMode::NoStop,
                _ => bail!("宏执行方式应为 1～6"),
            };
            let count = count.parse()?;
            ensure!((1..=MAX_COUNT).contains(&count), "宏执行次数应为 1～{MAX_COUNT}");
            ensure!(
                !parse_sequence(sequence)?.is_empty(),
                "请提供宏步骤，清空宏槽使用 macro clear"
            );
            (
                Macro(slot),
                Edit::Macro {
                    slot,
                    mode,
                    count,
                    sequence: (*sequence).into(),
                    name: args.get(6).map(|name| name.trim().into()),
                },
            )
        },
        ["macro", "clear", slot] => {
            let slot = macro_slot(slot)?;
            (
                Macro(slot),
                Edit::Macro {
                    slot,
                    mode: MacroMode::StopOnRelease,
                    count: 1,
                    sequence: String::new(),
                    name: Some(format!("M{slot}")),
                },
            )
        },
        _ => bail!("{HELP}"),
    };
    Ok((query, Some(edit)))
}

pub(super) async fn run(args: &[&str]) -> Result<()> {
    if args == ["light", "modes"] {
        let modes = |name: fn(u8) -> Option<&'static str>| {
            (0..=u8::MAX)
                .filter_map(|id| name(id).map(|label| (id, label)))
                .collect::<BTreeMap<_, _>>()
        };
        let result = json!({"backlight": modes(backlight_mode), "logo": modes(zone_mode), "ambient": modes(zone_mode)});
        println!("{}", serde_json::to_string_pretty(&result)?);
        return Ok(());
    }
    if args == ["inspect"] {
        let interfaces = vendor_atk::inspect()?;
        println!("373B:12AE · {} 个集合", interfaces.len());
        for i in interfaces {
            let reports = i.reports.map_or_else(
                || "无法读取描述符".to_owned(),
                |[input, output, feature]| format!("In={input} Out={output} Feature={feature}"),
            );
            println!(
                "MI_{:02} {:04X}/{:04X} {:04X} {reports} {}",
                i.number,
                i.page,
                i.usage,
                i.release,
                if i.control() { "控制接口" } else { "" }
            );
        }
        return Ok(());
    }
    let (query, edit) = parse(args)?;
    let mut client = KeyboardClient::connect_or_direct().await?;
    let mut state = checked(client.command(0, KeyboardCommand::Refresh).await?)?;
    ensure!(state.connection == Connection::Online, "键盘离线");
    if let Some(edit) = edit {
        let command = edit.command(&state)?;
        state = checked(client.command(state.generation, command).await?)?;
    }
    println!("{}", serde_json::to_string_pretty(&query.result(&state)?)?);
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/bin/periph-cli/keyboard.rs"]
mod tests;
