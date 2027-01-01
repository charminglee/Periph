use std::time::{Duration, Instant};

use anyhow::{Result, bail, ensure};
use device_core::Connection;
use device_core::gamepad::Button;
use periph::ipc::GamepadClient;
use periph::platform::gamepad::Monitor;

pub(super) async fn run(args: &[&str]) -> Result<()> {
    let duration = match args {
        ["test"] => Some(10),
        ["test", secs] => Some(secs.parse::<u64>()?),
        ["list" | "inspect"] => None,
        _ => bail!("pad list | pad inspect | pad test [1～300 秒]"),
    };
    if let Some(n) = duration {
        ensure!((1..=300).contains(&n), "检测时长应为 1～300 秒");
    }
    let snapshot = GamepadClient::list().await?;
    if let Some(error) = snapshot.error {
        eprintln!("{error}");
    }
    let devices: Vec<_> = snapshot
        .devices
        .into_iter()
        .filter(|p| p.connection == Connection::Online)
        .collect();
    if args == ["inspect"] {
        let data: Vec<_> = devices
            .iter()
            .map(|pad| {
                serde_json::json!({
                    "id":pad.id,"model":pad.model,"name":pad.name,"transport":pad.transport,
                    "product_name":pad.product_name,"firmware":pad.firmware,"battery":pad.battery,
                    "vid":if pad.model.is_sony(){"054C"}else{"045E"},
                    "pid":format!("{:04X}",pad.pid),"hid_pid":(pad.hid_pid!=0).then(||format!("{:04X}",pad.hid_pid)),
                    "edition":pad.edition,"color_code":pad.color_code,"temporary":pad.temporary,
                    "linked":pad.linked,"error":pad.error
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&data)?);
        return Ok(());
    }
    for pad in &devices {
        println!("#{} {} · {}", pad.id, pad.name, pad.transport.label());
    }
    let Some(seconds) = duration else { return Ok(()) };
    ensure!(!devices.is_empty(), "没有在线手柄");
    let mut monitor = Monitor::for_cli();
    monitor.sync(&devices);
    let start = Instant::now();
    let mut previous = std::collections::BTreeMap::new();
    let mut received = false;
    while start.elapsed() < Duration::from_secs(seconds) {
        let readings = monitor.readings();
        for pad in &devices {
            let Some(reading) = readings.get(&pad.id) else { continue };
            if let Some(error) = &reading.error {
                if previous.insert(pad.id, error.clone()).as_ref() != Some(error) {
                    eprintln!("#{} {error}", pad.id);
                }
                continue;
            }
            let Some(input) = reading.input else { continue };
            received = true;
            let keys = Button::ALL
                .into_iter()
                .filter(|b| input.buttons & b.bit() != 0)
                .map(|b| b.label(pad.model))
                .collect::<Vec<_>>();
            let axes = [input.left, input.right, input.triggers].map(|pair| pair.map(|v| (v * 100.).round() as i32));
            let last = reading.last.map_or("—", |b| b.label(pad.model));
            let text = format!(
                "按键 [{}]  左 {:?}  右 {:?}  扳机 {:?}  最近 {last}",
                keys.join(" "),
                axes[0],
                axes[1],
                axes[2]
            );
            if previous.get(&pad.id) != Some(&text) {
                println!("#{} {text}", pad.id);
                previous.insert(pad.id, text);
            }
        }
        if readings.values().all(|r| r.error.is_some()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(32)).await;
    }
    ensure!(received, "没有收到有效手柄输入");
    Ok(())
}
