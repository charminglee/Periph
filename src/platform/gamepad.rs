mod dualsense;
mod xbox;
mod xbox_status;
mod xusb;

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};
use std::thread;

use anyhow::Result;
use device_core::Connection;
use device_core::gamepad::{Button, Gamepad, Input, Model, Transport};
use hidapi::{BusType, DeviceInfo, HidApi};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use windows_sys::Win32::Devices::HumanInterfaceDevice::GUID_DEVINTERFACE_HID;
use windows_sys::Win32::Devices::Properties::*;
use windows_sys::Win32::Foundation::DEVPROPKEY;
pub(crate) use xbox_status::cached_series_identities;

static CHANGED: AtomicBool = AtomicBool::new(false);

pub(crate) struct Notifications(HCMNOTIFICATION);

impl Notifications {
    pub(crate) fn register() -> Self {
        unsafe extern "system" fn changed(
            _: HCMNOTIFICATION,
            _: *const c_void,
            _: CM_NOTIFY_ACTION,
            _: *const CM_NOTIFY_EVENT_DATA,
            _: u32,
        ) -> u32 {
            CHANGED.store(true, Relaxed);
            0
        }
        let filter = CM_NOTIFY_FILTER {
            cbSize: size_of::<CM_NOTIFY_FILTER>() as u32,
            FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
            u: CM_NOTIFY_FILTER_0 {
                DeviceInterface: CM_NOTIFY_FILTER_0_0 {
                    ClassGuid: GUID_DEVINTERFACE_HID,
                },
            },
            ..Default::default()
        };
        let mut handle = null_mut();
        if unsafe { CM_Register_Notification(&filter, null(), Some(changed), &mut handle) } != CR_SUCCESS {
            handle = null_mut();
        }
        Self(handle)
    }

    pub(crate) fn changed(&self) -> bool {
        CHANGED.swap(false, Relaxed)
    }
}

impl Drop for Notifications {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CM_Unregister_Notification(self.0);
            }
        }
    }
}

fn property<const N: usize>(node: u32, key: &DEVPROPKEY) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    let mut size = N as u32;
    let mut kind = 0;
    let status = unsafe { CM_Get_DevNode_PropertyW(node, key, &mut kind, bytes.as_mut_ptr(), &mut size, 0) };
    (status == CR_SUCCESS && size == N as u32).then_some(bytes)
}

fn product_name(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty() && !value.chars().any(char::is_control)).then(|| value.to_owned())
}

fn usb_product_name(node: u32) -> Option<String> {
    let mut value = [0u16; 256];
    let mut size = size_of_val(&value) as u32;
    let mut kind = 0;
    let result = unsafe {
        CM_Get_DevNode_PropertyW(
            node,
            &DEVPKEY_Device_BusReportedDeviceDesc,
            &mut kind,
            value.as_mut_ptr().cast(),
            &mut size,
            0,
        )
    };
    if result != CR_SUCCESS || kind != DEVPROP_TYPE_STRING {
        return None;
    }
    let len = value.iter().position(|&ch| ch == 0)?;
    product_name(&String::from_utf16_lossy(&value[..len]))
}

#[derive(Default)]
struct Location {
    parents:   Vec<String>,
    container: Option<u128>,
    arrival:   u64,
}

fn instance_id(path: &str) -> Option<[u16; 256]> {
    let path: Vec<_> = path.encode_utf16().chain([0]).collect();
    let mut id = [0u16; 256];
    let mut kind = 0;
    let mut size = size_of_val(&id) as u32;
    unsafe {
        if CM_Get_Device_Interface_PropertyW(
            path.as_ptr(),
            &DEVPKEY_Device_InstanceId,
            &mut kind,
            id.as_mut_ptr().cast(),
            &mut size,
            0,
        ) != CR_SUCCESS
            || kind != DEVPROP_TYPE_STRING
            || id[0] == 0
            || !id.contains(&0)
        {
            return None;
        }
    }
    Some(id)
}

fn location(path: &str) -> Option<Location> {
    let id = instance_id(path)?;
    let mut node = 0;
    (unsafe { CM_Locate_DevNodeW(&mut node, id.as_ptr(), 0) } == CR_SUCCESS).then(|| node_location(node))
}

fn node_location(mut node: u32) -> Location {
    let mut id = [0u16; 256];
    let arrival = property(node, &DEVPKEY_Device_LastArrivalDate)
        .map(u64::from_le_bytes)
        .unwrap_or_default();
    let container = property::<16>(node, &DEVPKEY_Device_ContainerId)
        .map(|mut bytes| {
            bytes[0..4].reverse();
            bytes[4..6].reverse();
            bytes[6..8].reverse();
            u128::from_be_bytes(bytes)
        })
        .filter(|id| !matches!(*id, 0 | 0x00000000_0000_0000_FFFF_FFFFFFFFFFFF));
    let mut parents = Vec::new();
    for _ in 0..8 {
        unsafe {
            if CM_Get_Parent(&mut node, node, 0) != CR_SUCCESS
                || CM_Get_Device_IDW(node, id.as_mut_ptr(), id.len() as u32, 0) != CR_SUCCESS
            {
                break;
            }
        }
        let Some(len) = id.iter().position(|&ch| ch == 0) else {
            break;
        };
        let name = String::from_utf16_lossy(&id[..len]).to_ascii_uppercase();
        let done = name.starts_with("BTHENUM\\DEV_")
            || name.starts_with("BTHLE\\DEV_")
            || name.starts_with("USB\\ROOT_")
            || name.starts_with("ROOT\\");
        parents.push(name);
        if done {
            break;
        }
    }
    Location {
        parents,
        container,
        arrival,
    }
}

fn address(value: &str) -> Option<String> {
    let compact = value.replace([':', '-'], "").to_ascii_uppercase();
    (compact.len() == 12
        && compact.bytes().all(|v| v.is_ascii_hexdigit())
        && !matches!(compact.as_str(), "000000000000" | "FFFFFFFFFFFF"))
    .then_some(compact)
}

const MODELS: &[(Model, u16, u16, &[u16])] = &[
    (Model::DualSense, 0x054C, 0x0CE6, &[0x0CE6]),
    (Model::XboxSeries, 0x045E, 0x0B12, &[0x0B13]),
    (Model::XboxOneS, 0x045E, 0x02EA, &[0x02E0, 0x02FD, 0x0B20]),
    (Model::XboxElite2, 0x045E, 0x0B00, &[0x0B05, 0x0B22]),
];

fn model_for(vid: u16, pid: u16, transport: Transport) -> Option<Model> {
    MODELS.iter().find_map(|&(model, vendor, usb, bt)| {
        (vid == vendor
            && match transport {
                Transport::Usb => usb == pid,
                Transport::Bluetooth => bt.contains(&pid),
                Transport::Unknown => false,
            })
        .then_some(model)
    })
}

fn classify(vid: u16, hid_pid: u16, parents: &[String]) -> Option<(Model, Transport, u16, Option<String>)> {
    if parents
        .iter()
        .any(|name| name.starts_with(r"ROOT\VIGEM") || name.starts_with(r"ROOT\VIRTUAL"))
    {
        return None;
    }
    let mut usb = None;
    for name in parents {
        let mut fields = name.split('\\');
        let bus = fields.next()?;
        let hardware = fields.next()?;
        if matches!(bus, "BTHENUM" | "BTHLEDEVICE" | "BTHLE") {
            let pid = if (vid, hid_pid) == (0x045E, 0x02FF) {
                parents.iter().find_map(|p| {
                    let (vendor, suffix) = p.split_once("_PID&")?;
                    if !vendor.ends_with("045E") {
                        return None;
                    }
                    u16::from_str_radix(suffix.get(..4)?, 16).ok()
                })?
            } else {
                hid_pid
            };
            let model = model_for(vid, pid, Transport::Bluetooth)?;
            let key = parents.iter().find_map(|p| {
                p.strip_prefix("BTHENUM\\DEV_")
                    .or_else(|| p.strip_prefix("BTHLE\\DEV_"))
                    .and_then(|s| s.split('\\').next())
                    .and_then(address)
            });
            return Some((model, Transport::Bluetooth, pid, key));
        }
        if bus == "USB" {
            let Some(raw) = hardware.strip_prefix(&format!("VID_{vid:04X}&PID_")) else {
                break;
            };
            let pid = u16::from_str_radix(raw.get(..4)?, 16).ok()?;
            if pid == 0x02FF {
                continue;
            }
            let Some(model) = model_for(vid, pid, Transport::Usb) else {
                break;
            };
            if model.is_sony() && hid_pid != pid {
                return None;
            }
            let serial = fields
                .next()
                .filter(|s| !s.contains('&') && s.len() >= 6 && !s.chars().all(|c| c == '0'))
                .map(|s| format!("usb-{s}"));
            usb = Some((model, Transport::Usb, pid, serial));
            if !hardware.contains("&MI_") && !hardware.contains("&IG_") {
                break;
            }
        }
    }
    usb
}

#[derive(Clone)]
pub(crate) struct Endpoint {
    pub pad: Gamepad,
    pub identity: Option<String>,
    pub xbox_usb_identity: Option<String>,
    pub arrival: u64,
}

pub(crate) fn edition(code: &str) -> Option<&'static str> {
    dualsense::edition(code)
}

fn detect(hid: &DeviceInfo, previous: &[Endpoint], retry: bool) -> Option<Endpoint> {
    let path = hid.path().to_str().ok()?;
    let loc = location(path).unwrap_or_default();
    let (model, transport, pid, mut identity) =
        classify(hid.vendor_id(), hid.product_id(), &loc.parents).or_else(|| {
            if !loc.parents.is_empty() || !matches!(hid.bus_type(), BusType::Bluetooth) {
                return None;
            }
            let model = model_for(hid.vendor_id(), hid.product_id(), Transport::Bluetooth)?;
            Some((model, Transport::Bluetooth, hid.product_id(), None))
        })?;
    let mut pad = Gamepad {
        model,
        product_name: hid.product_string().and_then(product_name),
        transport,
        path: path.to_owned(),
        container: loc.container,
        pid,
        hid_pid: hid.product_id(),
        connection: Connection::Online,
        ..Default::default()
    };
    if transport == Transport::Bluetooth {
        identity = identity.or_else(|| hid.serial_number().and_then(address));
    } else if model.is_sony() {
        let previous = previous.iter().find(|d| {
            d.pad.path == path
                && d.arrival == loc.arrival
                && d.pad.container == loc.container
                && d.pad.transport == transport
                && d.pad.pid == pid
        });
        if let Some(known) = previous
            && (!retry
                || (loc.arrival != 0
                    && known.identity.is_some()
                    && known.pad.color_code.is_some()
                    && known.pad.firmware.is_some()))
        {
            let mut cached = known.clone();
            if pad.product_name.is_some() {
                cached.pad.product_name = pad.product_name;
            }
            return Some(cached);
        }
        identity = None;
        if let Ok(info) = dualsense::identify(path) {
            identity = info.address.map(|a| a.map(|v| format!("{v:02X}")).concat());
            pad.color_code = info.color_code;
            pad.firmware = info.firmware;
        }
        if let Some(known) = previous
            && loc.arrival != 0
            && (identity.is_none() || identity == known.identity)
        {
            identity = identity.or_else(|| known.identity.clone());
            pad.color_code = pad.color_code.or_else(|| known.pad.color_code.clone());
            pad.firmware = pad.firmware.or_else(|| known.pad.firmware.clone());
        }
    }
    Some(Endpoint {
        pad,
        identity,
        xbox_usb_identity: None,
        arrival: loc.arrival,
    })
}

fn instance_ids(bus: &str) -> Vec<u16> {
    let filter: Vec<_> = bus.encode_utf16().chain([0]).collect();
    let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
    let mut count = 0;
    if unsafe { CM_Get_Device_ID_List_SizeW(&mut count, filter.as_ptr(), flags) } != CR_SUCCESS || count == 0 {
        return vec![];
    }
    let mut list = vec![0u16; count as usize];
    if unsafe { CM_Get_Device_ID_ListW(filter.as_ptr(), list.as_mut_ptr(), count, flags) } != CR_SUCCESS {
        return vec![];
    }
    list
}

// 部分 Xbox 驱动只公开 GIP 设备。使用实际 USB 容器匹配 GameInput，不能按玩家槽位推断。
fn add_usb_xbox(devices: &mut Vec<Endpoint>) {
    let list = instance_ids("USB");
    for id in list.split_inclusive(|&unit| unit == 0) {
        let Some((&0, raw)) = id.split_last() else { continue };
        let instance = String::from_utf16_lossy(raw).to_ascii_uppercase();
        let Some(product) = instance.strip_prefix(r"USB\VID_045E&PID_") else {
            continue;
        };
        if product.as_bytes().get(4) != Some(&b'\\') {
            continue;
        }
        let mut node = 0;
        if unsafe { CM_Locate_DevNodeW(&mut node, id.as_ptr(), 0) } != CR_SUCCESS {
            continue;
        }
        let mut loc = node_location(node);
        if !loc.parents.iter().any(|s| s.starts_with(r"USB\ROOT_")) {
            continue;
        }
        loc.parents.insert(0, instance);
        let Some((model, transport, pid, identity)) = classify(0x045E, 0, &loc.parents) else {
            continue;
        };
        let Some(container) = loc.container else { continue };
        if let Some(ep) = devices
            .iter_mut()
            .find(|ep| ep.pad.model == model && ep.pad.transport == transport && ep.pad.container == Some(container))
        {
            if ep.identity.is_none() {
                ep.identity = identity;
            }
            if ep.pad.product_name.is_none() {
                ep.pad.product_name = usb_product_name(node);
            }
            continue;
        }
        let pad = Gamepad {
            model,
            product_name: usb_product_name(node),
            transport,
            pid,
            path: format!("gip:{container:032x}"),
            container: Some(container),
            connection: Connection::Online,
            ..Default::default()
        };
        devices.push(Endpoint {
            pad,
            identity,
            xbox_usb_identity: None,
            arrival: loc.arrival,
        });
    }
}

pub(crate) fn scan(previous: &[Endpoint], retry: bool) -> Result<Vec<Endpoint>> {
    let api = HidApi::new()?;
    let mut devices = Vec::<Endpoint>::new();
    for hid in api
        .device_list()
        .filter(|h| matches!(h.vendor_id(), 0x054C | 0x045E) && h.usage_page() == 1 && h.usage() == 5)
    {
        if let Some(endpoint) = detect(hid, previous, retry) {
            let pad = &endpoint.pad;
            if devices.iter().any(|old| {
                old.pad.path == pad.path
                    || (pad.container.is_some()
                        && old.pad.container == pad.container
                        && old.pad.model == pad.model
                        && old.pad.transport == pad.transport
                        && old.identity == endpoint.identity)
            }) {
                continue;
            }
            devices.push(endpoint);
        }
    }
    add_usb_xbox(&mut devices);
    let now = device_core::timestamp();
    for ep in &mut devices {
        let last = previous.iter().find(|old| {
            !retry
                && old.pad.path == ep.pad.path
                && old.pad.model == ep.pad.model
                && old.pad.pid == ep.pad.pid
                && old.pad.transport == ep.pad.transport
                && old.pad.container == ep.pad.container
                && old.arrival == ep.arrival
                && old.identity == ep.identity
        });
        ep.pad.battery = last
            .and_then(|old| old.pad.battery)
            .filter(|reading| (reading.updated..reading.updated + 30).contains(&now));
        if ep.pad.model.is_sony() {
            if ep.pad.battery.is_none() {
                ep.pad.battery = dualsense::battery(&ep.pad.path, ep.pad.transport);
            }
        } else {
            ep.pad.firmware = last.and_then(|old| old.pad.firmware.clone());
            ep.xbox_usb_identity = last.and_then(|old| old.xbox_usb_identity.clone());
        }
    }
    xbox_status::refresh(&mut devices);
    devices.sort_by_key(|ep| ep.pad.transport != Transport::Usb);
    Ok(devices)
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reading {
    pub input: Option<Input>,
    pub last:  Option<Button>,
    pub error: Option<String>,
}

impl Reading {
    fn update(&mut self, input: Input) {
        if let Some(prev) = self.input {
            let pressed = input.buttons & !prev.buttons;
            if pressed != 0 {
                self.last = Button::ALL.into_iter().find(|b| pressed & b.bit() != 0);
            }
        }
        self.input = Some(input);
    }
}

struct Reader {
    generation: u64,
    stop:       Arc<AtomicBool>,
    state:      Arc<Mutex<Reading>>,
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

#[derive(Default)]
pub struct Monitor {
    readers:    BTreeMap<u64, Reader>,
    background: bool,
}

impl Monitor {
    pub fn for_cli() -> Self {
        Self {
            background: true,
            ..Self::default()
        }
    }

    pub fn sync(&mut self, devices: &[Gamepad]) {
        self.readers.retain(|&id, reader| {
            reader.state.lock().unwrap().error.is_none()
                && devices
                    .iter()
                    .any(|p| p.id == id && p.generation == reader.generation && p.connection == Connection::Online)
        });
        let background = self.background;
        for pad in devices.iter().filter(|p| p.connection == Connection::Online) {
            self.readers.entry(pad.id).or_insert_with(|| {
                let pad = pad.clone();
                let reader = Reader {
                    generation: pad.generation,
                    stop:       Arc::new(AtomicBool::new(false)),
                    state:      Arc::new(Mutex::new(Reading::default())),
                };
                let state = reader.state.clone();
                let stop = reader.stop.clone();
                thread::spawn(move || {
                    let emit = |input| state.lock().unwrap().update(input);
                    let result = if pad.model.is_sony() {
                        dualsense::monitor(&pad.path, pad.transport, &stop, emit)
                    } else {
                        xbox::monitor(&pad, &stop, background, emit)
                    };
                    if let Err(error) = result {
                        *state.lock().unwrap() = Reading {
                            error: Some(format!("{error:#}")),
                            ..Default::default()
                        };
                    }
                });
                reader
            });
        }
    }

    pub fn readings(&self) -> BTreeMap<u64, Reading> {
        self.readers
            .iter()
            .map(|(&id, reader)| (id, reader.state.lock().unwrap().clone()))
            .collect()
    }
}

#[cfg(test)]
#[path = "../tests/platform/gamepad.rs"]
mod tests;
