use std::collections::BTreeMap;
use std::sync::{Mutex, Once, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use device_core::gamepad::{Battery, ChargeStatus, Gamepad, Model, Transport};
use windows::Devices::Bluetooth::GenericAttributeProfile::{
    GattCharacteristicUuids,
    GattCommunicationStatus,
    GattServiceUuids,
};
use windows::Devices::Bluetooth::{BluetoothCacheMode, BluetoothConnectionStatus, BluetoothLEDevice};
use windows::Gaming::Input::Custom::{
    GameControllerFactoryManager,
    GameControllerVersionInfo,
    ICustomGameControllerFactory,
    ICustomGameControllerFactory_Impl,
    IGameControllerProvider,
};
use windows::Gaming::Input::{IGameController, RawGameController};
use windows::Storage::Streams::DataReader;
use windows::System::Power::BatteryStatus;
use windows::Win32::Foundation::E_NOTIMPL;
use windows::core::{GUID, IInspectable, Interface, Ref, Result, RuntimeType, Weak, implement};
use windows_future::IAsyncOperation;

use super::{Endpoint, MODELS, xusb};

fn wait<T: RuntimeType+Send+'static>(op: IAsyncOperation<T>, deadline: Instant) -> Option<T> {
    let (tx, rx) = mpsc::channel();
    op.when(move |result| {
        let _ = tx.send(result);
    })
    .ok()?;
    match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        Ok(result) => result.ok(),
        Err(_) => {
            let _ = op.Cancel();
            None
        },
    }
}

fn read(
    device: &BluetoothLEDevice,
    service: GUID,
    characteristic: GUID,
    mode: BluetoothCacheMode,
    deadline: Instant,
) -> Option<Vec<u8>> {
    let services = wait(device.GetGattServicesForUuidAsync(service).ok()?, deadline)?;
    let service = services.Services().ok()?.GetAt(0).ok()?;
    let chars = wait(service.GetCharacteristicsForUuidAsync(characteristic).ok()?, deadline)?;
    let value = chars.Characteristics().ok()?.GetAt(0).ok()?;
    let result = wait(value.ReadValueWithCacheModeAsync(mode).ok()?, deadline)?;
    if result.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let buffer = result.Value().ok()?;
    let len = buffer.Length().ok()?;
    if !(1..=32).contains(&len) {
        return None;
    }
    let mut data = vec![0; len as usize];
    DataReader::FromBuffer(&buffer).ok()?.ReadBytes(&mut data).ok()?;
    Some(data)
}

fn ble_battery(bytes: &[u8]) -> Option<Battery> {
    let &[level @ 0..=100] = bytes else { return None };
    Some(Battery {
        level,
        status: ChargeStatus::Unknown,
        updated: device_core::timestamp(),
    })
}

fn ble_firmware(bytes: &[u8]) -> Option<String> {
    let value = std::str::from_utf8(bytes).ok()?.trim_end_matches('\0').trim();
    let mut count = 0;
    let mut nonzero = false;
    for part in value.split('.') {
        if !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        nonzero |= part.parse::<u16>().ok()? != 0;
        count += 1;
    }
    (nonzero && (2..=4).contains(&count)).then(|| value.to_owned())
}

fn usb_identity(serial: &[u8]) -> Option<String> {
    // Series 的 USB 实例名是蓝牙序列号 14 个字节的十六进制表示。
    let serial: &[u8; 14] = serial.try_into().ok()?;
    if !serial.iter().all(u8::is_ascii_alphanumeric) || serial.iter().all(|&b| b == serial[0]) {
        return None;
    }
    Some(format!("usb-{}", serial.map(|b| format!("{b:02X}")).concat()))
}

// 只为旧版登记过的离线蓝牙记录补全身份。缓存不提供连接状态、电量或固件。
pub(crate) fn cached_series_identities(known: impl Fn(&str) -> bool) -> Vec<(String, String)> {
    let deadline = Instant::now() + Duration::from_millis(350);
    super::instance_ids("BTHLE")
        .split(|&u| u == 0)
        .filter_map(|id| {
            let name = String::from_utf16_lossy(id).to_ascii_uppercase();
            super::address(name.strip_prefix("BTHLE\\DEV_")?.split('\\').next()?)
        })
        .filter(|addr| known(addr))
        .take_while(|_| Instant::now() < deadline)
        .filter_map(|addr| {
            let address = u64::from_str_radix(&addr, 16).ok()?;
            let device = wait(BluetoothLEDevice::FromBluetoothAddressAsync(address).ok()?, deadline)?;
            if device.ConnectionStatus().ok()? != BluetoothConnectionStatus::Disconnected {
                return None;
            }
            let service = GattServiceUuids::DeviceInformation().ok()?;
            let cached = |uuid| read(&device, service, uuid, BluetoothCacheMode::Cached, deadline);
            let id = cached(GattCharacteristicUuids::PnpId().ok()?)?;
            if !matches!(id.as_slice(), [2, 0x5E, 0x04, 0x13, 0x0B, _, _]) {
                return None;
            }
            let serial = cached(GattCharacteristicUuids::SerialNumberString().ok()?)?;
            Some((addr, usb_identity(&serial)?))
        })
        .collect()
}

fn bluetooth(ep: &mut Endpoint) -> Option<()> {
    let deadline = Instant::now() + Duration::from_millis(750);
    let addr = u64::from_str_radix(ep.identity.as_deref()?, 16).ok()?;
    let device = wait(BluetoothLEDevice::FromBluetoothAddressAsync(addr).ok()?, deadline)?;
    if device.ConnectionStatus().ok()? != BluetoothConnectionStatus::Connected {
        return None;
    }
    let pad = &mut ep.pad;
    if pad.model == Model::XboxSeries && ep.xbox_usb_identity.is_none() {
        let serial_deadline = deadline.min(Instant::now() + Duration::from_millis(250));
        ep.xbox_usb_identity = GattServiceUuids::DeviceInformation()
            .ok()
            .zip(GattCharacteristicUuids::SerialNumberString().ok())
            .and_then(|(service, serial)| read(&device, service, serial, BluetoothCacheMode::Uncached, serial_deadline))
            .and_then(|data| usb_identity(&data));
    }
    if pad.battery.is_none() {
        pad.battery = read(
            &device,
            GattServiceUuids::Battery().ok()?,
            GattCharacteristicUuids::BatteryLevel().ok()?,
            BluetoothCacheMode::Uncached,
            deadline,
        )
        .and_then(|data| ble_battery(&data));
    }
    if pad.firmware.is_none() && Instant::now() < deadline {
        pad.firmware = read(
            &device,
            GattServiceUuids::DeviceInformation().ok()?,
            GattCharacteristicUuids::FirmwareRevisionString().ok()?,
            BluetoothCacheMode::Uncached,
            deadline,
        )
        .and_then(|data| ble_firmware(&data));
    }
    Some(())
}

// GIP 的完整固件号只在提供程序上可见。使用弱引用，断开后不留住设备。
static PROVIDERS: Mutex<Vec<Weak<IGameControllerProvider>>> = Mutex::new(Vec::new());

#[implement(ICustomGameControllerFactory)]
struct FirmwareObserver;

impl ICustomGameControllerFactory_Impl for FirmwareObserver_Impl {
    fn CreateGameController(&self, provider: Ref<IGameControllerProvider>) -> Result<IInspectable> {
        let weak = provider.ok()?.downgrade()?;
        let mut live = PROVIDERS.lock().unwrap();
        live.retain(|p| p.upgrade().is_some());
        live.push(weak);
        // 明确拒绝创建自定义控制器，不注册输入接收器。
        Err(E_NOTIMPL.into())
    }

    fn OnGameControllerAdded(&self, _: Ref<IGameController>) -> Result<()> {
        Ok(())
    }

    fn OnGameControllerRemoved(&self, _: Ref<IGameController>) -> Result<()> {
        Ok(())
    }
}

fn version(v: GameControllerVersionInfo) -> Option<String> {
    (v != GameControllerVersionInfo::default()).then(|| format!("{}.{}.{}.{}", v.Major, v.Minor, v.Build, v.Revision))
}

fn usb_battery(status: BatteryStatus, remaining: i32, capacity: i32) -> Option<Battery> {
    if capacity <= 0 || !(0..=capacity).contains(&remaining) {
        return None;
    }
    let status = match status {
        BatteryStatus::Charging => ChargeStatus::Charging,
        BatteryStatus::Discharging => ChargeStatus::Discharging,
        BatteryStatus::Idle if remaining == capacity => ChargeStatus::Full,
        BatteryStatus::Idle => ChargeStatus::Discharging,
        _ => return None,
    };
    Some(Battery {
        level: ((i64::from(remaining) * 100 + i64::from(capacity) / 2) / i64::from(capacity)) as u8,
        status,
        updated: device_core::timestamp(),
    })
}

fn report(controller: &RawGameController) -> Option<Battery> {
    let data = controller.TryGetBatteryReport().ok()?;
    usb_battery(
        data.Status().ok()?,
        data.RemainingCapacityInMilliwattHours().ok()?.Value().ok()?,
        data.FullChargeCapacityInMilliwattHours().ok()?.Value().ok()?,
    )
}

fn unique<T>(mut values: impl Iterator<Item=T>) -> Option<T> {
    let first = values.next()?;
    values.next().is_none().then_some(first)
}

fn usb(pad: &mut Gamepad, deadline: Instant) {
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| {
        let factory: ICustomGameControllerFactory = FirmwareObserver.into();
        for &(model, vid, pid, _) in MODELS {
            if !model.is_sony() {
                let _ = GameControllerFactoryManager::RegisterCustomFactoryForHardwareId(&factory, vid, pid);
            }
        }
    });
    // WGI 首次枚举异步完成。多个同型号 USB 无法通过槽位或枚举顺序匹配。
    while let Ok(controllers) = RawGameController::RawGameControllers() {
        if let Some(controller) = unique(controllers.into_iter().filter(|c| {
            c.HardwareVendorId() == Ok(0x045E) && c.HardwareProductId() == Ok(pad.pid) && c.IsWireless() == Ok(false)
        })) {
            if pad.battery.is_none() {
                pad.battery = report(&controller);
            }
            if pad.firmware.is_none() {
                let providers = PROVIDERS.lock().unwrap().clone();
                if let Some(provider) = unique(
                    providers
                        .iter()
                        .filter_map(Weak::upgrade)
                        .filter(|p| p.HardwareVendorId() == Ok(0x045E) && p.HardwareProductId() == Ok(pad.pid)),
                ) {
                    pad.firmware = provider.FirmwareVersionInfo().ok().and_then(version);
                    break;
                }
            } else {
                break;
            }
        }
        if Instant::now() >= deadline {
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }
}

pub(super) fn refresh(devices: &mut [Endpoint]) {
    let mut wired = BTreeMap::new();
    for ep in devices.iter_mut().filter(|ep| !ep.pad.model.is_sony()) {
        if ep.pad.transport == Transport::Usb {
            wired.entry(ep.pad.pid).or_insert_with(Vec::new).push(&mut ep.pad);
        } else if ep.pad.transport == Transport::Bluetooth
            && (ep.pad.battery.is_none()
                || ep.pad.firmware.is_none()
                || (ep.pad.model == Model::XboxSeries && ep.xbox_usb_identity.is_none()))
        {
            bluetooth(ep);
        }
    }

    let deadline = Instant::now() + Duration::from_millis(450);
    for pads in wired.values_mut() {
        if let [pad] = pads.as_mut_slice()
            && (pad.battery.is_none() || pad.firmware.is_none())
        {
            usb(pad, deadline);
        }
        for pad in pads {
            if pad.battery.is_none() {
                pad.battery = xusb::battery(pad);
            }
        }
    }
}

#[cfg(test)]
#[path = "../../tests/platform/gamepad/xbox_status.rs"]
mod tests;
