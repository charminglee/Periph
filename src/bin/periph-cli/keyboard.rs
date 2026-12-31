use anyhow::{Context, Result, bail, ensure};
use periph::single_instance;
use serde_json::json;
use vendor_atk::Keyboard;
use vendor_atk::keymap::Layer;

use super::HELP;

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
    fn parse(args: &[&str]) -> Result<Self> {
        Ok(match args {
            ["info"] => Self::Info,
            ["params", "get"] => Self::Params,
            ["slot", "list"] => Self::Slots,
            ["actuation", "get"] => Self::Actuation(None),
            ["actuation", "get", key] => {
                let key = vendor_atk::layout::KEYS
                    .iter()
                    .find(|k| k.name.eq_ignore_ascii_case(key))
                    .with_context(|| format!("未知物理键 {key}"))?;
                Self::Actuation(Some(key.name))
            },
            ["light", "get"] => Self::Lighting,
            ["keymap", "get", "base"] => Self::Keymap(Layer::Base),
            ["keymap", "get", "fn"] => Self::Keymap(Layer::Fn),
            ["macro", "list"] => Self::Macros,
            ["macro", "get", slot] => {
                let [b'M' | b'm', n @ b'1'..=b'8'] = slot.as_bytes() else {
                    bail!("宏槽应为 M1～M8");
                };
                Self::Macro(n - b'0')
            },
            _ => bail!("键盘仅支持只读查询\n{HELP}"),
        })
    }
}

pub(super) fn run(args: &[&str]) -> Result<()> {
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
    let query = KeyboardQuery::parse(args)?;
    let _lock = single_instance(r"Local\Periph.ATK.373B.12AE")?.context("另一个进程正在读取 ATK 键盘")?;
    let keyboard = Keyboard::open()?;
    let active = keyboard.active_slot()?;
    let result = match query {
        KeyboardQuery::Info => json!({
            "model": vendor_atk::MODEL, "firmware": keyboard.firmware,
            "slave_firmware": keyboard.slave_firmware, "active_slot": active, "params": keyboard.params()?
        }),
        KeyboardQuery::Params => json!(keyboard.params()?),
        KeyboardQuery::Slots => json!({"active_slot": active, "slots": [1, 2, 3, 4]}),
        KeyboardQuery::Actuation(key) => {
            let mut data = keyboard.actuation()?;
            if let Some(key) = key {
                data.keys.retain(|name, _| *name == key);
            }
            json!(data)
        },
        KeyboardQuery::Lighting => json!(keyboard.lighting()?),
        KeyboardQuery::Keymap(layer) => json!(keyboard.keymap(layer)?),
        KeyboardQuery::Macros => {
            let slots = keyboard.macros()?;
            json!(
                slots
                    .iter()
                    .map(|m| json!({
                        "slot": m.slot, "mode": m.mode, "count": m.count, "steps": m.steps.len()
                    }))
                    .collect::<Vec<_>>()
            )
        },
        KeyboardQuery::Macro(slot) => json!(
            keyboard
                .macros()?
                .get(usize::from(slot - 1))
                .context("宏槽读取不完整")?
        ),
    };
    ensure!(keyboard.active_slot()? == active, "读取期间板载配置已切换，请重试");
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/bin/periph-cli/keyboard.rs"]
mod tests;
