use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use std::{fs, thread};

use anyhow::{Context, Result, bail, ensure};
use device_core::gamepad::{Gamepad, GamepadCommand, GamepadSnapshot, Model, Transport};
use device_core::{Connection, DeviceImage, timestamp};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::{mpsc, watch};

use crate::ipc::{GamepadQueue, Job, Reply};
use crate::platform;
use crate::platform::gamepad::{self, Endpoint, Notifications};

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Record {
    id:           u64,
    model:        Model,
    product_name: Option<String>,
    firmware:     Option<String>,
    transport:    Transport,
    key:          String,
    other:        Option<String>,
    alias:        Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    image:        Option<DeviceImage>,
    color_code:   Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    xbox_usb:     Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    manual_only:  bool,
}

impl Record {
    fn matches(&self, key: &str) -> bool {
        self.key == key || self.other.as_deref() == Some(key)
    }

    fn activate(&mut self, key: &str, pad: &Gamepad) {
        if self.key != key {
            std::mem::swap(&mut self.key, self.other.as_mut().unwrap());
        }
        if pad.color_code.is_some() {
            self.color_code.clone_from(&pad.color_code);
        }
        if pad.product_name.is_some() {
            self.product_name.clone_from(&pad.product_name);
        }
        if pad.firmware.is_some() {
            self.firmware.clone_from(&pad.firmware);
        }
        self.transport = pad.transport;
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Book {
    salt:    [u8; 16],
    next:    u64,
    records: Vec<Record>,
}

impl Book {
    fn load(path: &std::path::Path) -> Result<Self> {
        match path.metadata() {
            Ok(info) => ensure!(info.len() <= 768 * 1024, "手柄配置文件过大"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut salt = [0; 16];
                getrandom::fill(&mut salt).map_err(|_| anyhow::anyhow!("无法创建手柄标识"))?;
                return Ok(Self {
                    salt,
                    next: 1,
                    records: Vec::new(),
                });
            },
            Err(e) => return Err(e.into()),
        }
        let book: Self = serde_json::from_slice(&fs::read(path)?)?;
        let mut ids = BTreeSet::new();
        let mut keys = BTreeSet::new();
        ensure!((1..(1 << 63)).contains(&book.next), "无效手柄编号");
        for record in &book.records {
            ensure!(
                record.id > 0 && record.id < book.next && ids.insert(record.id),
                "手柄编号冲突"
            );
            for key in std::iter::once(&record.key).chain(&record.other) {
                ensure!(
                    key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()) && keys.insert(key),
                    "无效或重复的手柄标识"
                );
            }
            if let Some(usb) = &record.xbox_usb {
                ensure!(
                    record.model == Model::XboxSeries && usb.len() == 64 && usb.bytes().all(|b| b.is_ascii_hexdigit()),
                    "无效的 Xbox 序列号摘要"
                );
            }
        }
        Ok(book)
    }

    fn fingerprint(&self, model: Model, identity: &str) -> String {
        let mut hash = Sha256::new();
        hash.update(self.salt);
        hash.update(serde_json::to_vec(&model).unwrap());
        hash.update(identity);
        format!("{:x}", hash.finalize())
    }

    fn register(&mut self, model: Model, transport: Transport, key: &str) -> &mut Record {
        if let Some(index) = self.records.iter().position(|r| r.model == model && r.matches(key)) {
            return &mut self.records[index];
        }
        let id = self.next;
        self.next += 1;
        self.records.push(Record {
            id,
            model,
            transport,
            key: key.to_owned(),
            other: None,
            product_name: None,
            firmware: None,
            alias: None,
            image: None,
            color_code: None,
            xbox_usb: None,
            manual_only: false,
        });
        self.records.last_mut().unwrap()
    }

    fn recover_xbox(&mut self, endpoints: &[Endpoint]) {
        let wired: BTreeSet<_> = endpoints
            .iter()
            .filter(|ep| ep.pad.model == Model::XboxSeries && ep.pad.transport == Transport::Usb)
            .filter_map(|ep| ep.identity.as_deref())
            .collect();
        if wired.is_empty() {
            return;
        }
        let pending: BTreeSet<_> = self
            .records
            .iter()
            .filter(|r| {
                r.model == Model::XboxSeries
                    && r.transport == Transport::Bluetooth
                    && r.other.is_none()
                    && r.xbox_usb.is_none()
                    && !r.manual_only
            })
            .map(|r| r.key.as_str())
            .collect();
        if pending.is_empty() {
            return;
        }
        let known = |addr: &str| pending.contains(self.fingerprint(Model::XboxSeries, addr).as_str());
        for (addr, usb) in gamepad::cached_series_identities(known) {
            if !wired.contains(usb.as_str()) {
                continue;
            }
            let bt = self.fingerprint(Model::XboxSeries, &addr);
            let hint = self.fingerprint(Model::XboxSeries, &usb);
            if let Some(record) = self.records.iter_mut().find(|r| r.key == bt) {
                record.xbox_usb = Some(hint);
            }
        }
    }

    fn associate_xbox(&mut self, conflicts: &BTreeSet<&str>) -> BTreeMap<u64, u64> {
        // 先统计所有已知蓝牙身份的序列号，再做一对一匹配，避免枚举顺序决定归属。
        let mut claims = BTreeMap::new();
        for usb in self.records.iter().filter_map(|r| r.xbox_usb.clone()) {
            *claims.entry(usb).or_insert(0) += 1;
        }
        let mut split = Vec::new();
        for record in &mut self.records {
            let (Some(other), Some(usb)) = (&record.other, &record.xbox_usb) else {
                continue;
            };
            let (wired, bt) = if record.transport == Transport::Usb {
                (&record.key, other)
            } else {
                (other, &record.key)
            };
            if claims[usb] != 1 || wired != usb {
                // 仅拆分与新读数冲突的自动关联。旧版和手动关联没有 xbox_usb。
                split.push((bt.clone(), usb.clone()));
                record.key = wired.clone();
                record.transport = Transport::Usb;
                record.other = None;
                record.xbox_usb = None;
                record.product_name = None;
                record.firmware = None;
            }
        }
        for (bt, usb) in split {
            self.register(Model::XboxSeries, Transport::Bluetooth, &bt).xbox_usb = Some(usb);
        }

        let mut merged = BTreeMap::new();
        for (usb, count) in claims {
            if count != 1 || conflicts.contains(usb.as_str()) {
                continue;
            }
            let Some(bt) = self.records.iter().position(|r| {
                r.xbox_usb.as_ref() == Some(&usb)
                    && r.transport == Transport::Bluetooth
                    && r.other.is_none()
                    && !r.manual_only
                    && !conflicts.contains(r.key.as_str())
            }) else {
                continue;
            };
            let Some(wired) = self.records.iter().position(|r| {
                r.key == usb
                    && r.model == Model::XboxSeries
                    && r.transport == Transport::Usb
                    && r.other.is_none()
                    && !r.manual_only
            }) else {
                continue;
            };
            if self.records[bt].alias.is_some()
                && self.records[wired].alias.is_some()
                && self.records[bt].alias != self.records[wired].alias
            {
                continue;
            }
            // 保留较早的编号，避免切换连接后设备选择和别名丢失。
            let (keep, remove) = if self.records[bt].id < self.records[wired].id {
                (bt, wired)
            } else {
                (wired, bt)
            };
            self.records[keep].other = Some(self.records[remove].key.clone());
            if self.records[keep].alias.is_none() {
                self.records[keep].alias = self.records[remove].alias.take();
            }
            if self.records[keep].image.is_none() {
                self.records[keep].image = self.records[remove].image.take();
            }
            self.records[keep].xbox_usb = Some(usb);
            merged.insert(self.records[keep].id, self.records[remove].id);
            self.records.remove(remove);
        }
        merged
    }

    fn edit(&mut self, state: &GamepadSnapshot, generation: u64, command: GamepadCommand) -> Result<()> {
        use GamepadCommand::*;
        let id = match &command {
            Refresh => return Ok(()),
            Rename { id, .. } | Customize { id, .. } | Link { id, .. } | Unlink { id } => *id,
        };
        let current = state
            .devices
            .iter()
            .find(|p| p.id == id && p.generation == generation)
            .context("手柄连接已更改，请刷新")?;
        let index = self
            .records
            .iter()
            .position(|r| r.id == id)
            .context("临时手柄无法保存关联或自定义设置")?;
        match command {
            Customize { appearance, .. } => {
                appearance.validate()?;
                self.records[index].alias = appearance.alias;
                self.records[index].image = appearance.image;
            },
            Rename { name, .. } => {
                let name = name.trim();
                ensure!(
                    name.chars().count() <= 32 && !name.chars().any(char::is_control),
                    "名称最多 32 个字符，不能包含控制字符"
                );
                self.records[index].alias = (!name.is_empty()).then(|| name.to_string());
            },
            Link { target, .. } => {
                ensure!(
                    current.connection == Connection::Online && !current.linked && !current.model.is_sony(),
                    "当前手柄不支持关联"
                );
                let other = state
                    .devices
                    .iter()
                    .find(|p| p.id == target)
                    .context("未找到要关联的手柄")?;
                ensure!(
                    other.connection == Connection::Missing
                        && !other.linked
                        && other.model == current.model
                        && other.transport != current.transport,
                    "只能关联同型号另一种连接方式的离线记录"
                );
                let source = self.records.remove(index);
                let saved = self
                    .records
                    .iter_mut()
                    .find(|r| r.id == target)
                    .context("未找到要关联的记录")?;
                saved.other = Some(std::mem::replace(&mut saved.key, source.key));
                saved.transport = source.transport;
                saved.product_name = source.product_name.or(saved.product_name.take());
                saved.alias = saved.alias.take().or(source.alias);
                saved.image = saved.image.take().or(source.image);
                saved.xbox_usb = None;
            },
            Unlink { .. } => {
                ensure!(self.records[index].other.take().is_some(), "手柄没有关联");
                self.records[index].xbox_usb = None;
                self.records[index].manual_only = current.model == Model::XboxSeries;
            },
            Refresh => unreachable!(),
        }
        Ok(())
    }
}

#[derive(Clone)]
struct Devices {
    path:         Option<PathBuf>,
    book:         Book,
    config_error: Option<String>,
    endpoints:    Vec<Endpoint>,
    state:        GamepadSnapshot,
    generation:   u64,
}

impl Devices {
    fn new(background: bool) -> Self {
        let config = platform::settings_path("gamepads.json").and_then(|path| Ok((Book::load(&path)?, path)));
        let (book, path, config_error) = match config {
            Ok((book, path)) => (book, background.then_some(path), None),
            Err(e) => (
                Book {
                    salt:    [0; 16],
                    next:    1,
                    records: vec![],
                },
                None,
                Some(format!("读取手柄配置失败，已保护原文件。{e:#}")),
            ),
        };
        Self {
            book,
            path,
            config_error,
            endpoints: vec![],
            state: GamepadSnapshot::default(),
            generation: timestamp() * 100000 + u64::from(std::process::id()),
        }
    }

    fn update(&mut self, endpoints: Vec<Endpoint>, mut book: Book) {
        let prev = &self.state.devices;
        let keys: Vec<_> = endpoints
            .iter()
            .map(|ep| ep.identity.as_deref().map(|s| book.fingerprint(ep.pad.model, s)))
            .collect();
        let mut seen = BTreeSet::new();
        let mut conflicts = BTreeSet::new();
        for (ep, key) in endpoints.iter().zip(&keys) {
            if let Some(key) = key.as_deref()
                && !seen.insert((key, ep.pad.transport == Transport::Usb))
            {
                conflicts.insert(key);
            }
        }
        let merged = if self.config_error.is_none() {
            for (ep, key) in endpoints.iter().zip(&keys) {
                let Some(key) = key.as_deref().filter(|k| !conflicts.contains(k)) else {
                    continue;
                };
                let usb = ep
                    .xbox_usb_identity
                    .as_deref()
                    .map(|s| book.fingerprint(ep.pad.model, s));
                let record = book.register(ep.pad.model, ep.pad.transport, key);
                if ep.pad.model == Model::XboxSeries
                    && ep.pad.transport == Transport::Bluetooth
                    && !record.manual_only
                    && (record.other.is_none() || record.xbox_usb.is_some())
                    && usb.is_some()
                {
                    record.xbox_usb = usb;
                }
            }
            book.associate_xbox(&conflicts)
        } else {
            BTreeMap::new()
        };
        let mut pads = BTreeMap::new();
        for (i, ep) in endpoints.iter().enumerate() {
            let mut pad = ep.pad.clone();
            let old = self.endpoints.iter().find(|e| {
                e.pad.path == pad.path
                    && e.arrival == ep.arrival
                    && e.pad.container == pad.container
                    && e.identity == ep.identity
            });
            let conflict = keys[i].as_deref().is_some_and(|key| conflicts.contains(key));
            if let Some(key) = keys[i].as_deref().filter(|_| !conflict && self.config_error.is_none()) {
                // USB 排在蓝牙前面。切换时两条有效连接重叠，只保留一份读数。
                let record = book.records.iter_mut().find(|r| r.matches(key)).unwrap();
                if pads.contains_key(&record.id) {
                    continue;
                }
                record.activate(key, &pad);
                pad.id = record.id;
            } else {
                pad.temporary = true;
                pad.id = prev
                    .iter()
                    .find(|p| old.is_some() && p.temporary && p.path == pad.path)
                    .map(|p| p.id)
                    .unwrap_or_else(|| {
                        self.generation += 1;
                        (1 << 63) | self.generation
                    });
                if conflict {
                    pad.error = Some("手柄标识重复，本次按独立连接检测".into())
                }
            }
            if old.is_some()
                && let Some(p) = prev.iter().find(|p| p.id == pad.id && p.path == pad.path)
            {
                pad.generation = p.generation;
            } else {
                self.generation += 1;
                pad.generation = self.generation;
            }
            pads.insert(pad.id, pad);
        }
        for record in &book.records {
            let pad = pads.entry(record.id).or_insert_with(|| {
                let generation = prev
                    .iter()
                    .find(|p| p.id == record.id && p.connection == Connection::Missing)
                    .map(|p| p.generation)
                    .unwrap_or_else(|| {
                        self.generation += 1;
                        self.generation
                    });
                Gamepad {
                    id: record.id,
                    model: record.model,
                    transport: record.transport,
                    generation,
                    ..Default::default()
                }
            });
            pad.color_code.clone_from(&record.color_code);
            pad.product_name.clone_from(&record.product_name);
            if pad.connection == Connection::Online
                && pad.firmware.is_none()
                && ((pad.model.is_sony() && pad.transport == Transport::Bluetooth)
                    || (pad.transport == Transport::Usb
                        && record.other.is_some()
                        && record.xbox_usb.as_ref() == Some(&record.key)))
            {
                pad.firmware.clone_from(&record.firmware);
            }
            pad.alias.clone_from(&record.alias);
            pad.image.clone_from(&record.image);
            pad.linked = record.other.is_some();
            pad.merged_from = merged
                .get(&record.id)
                .copied()
                .filter(|id| prev.iter().any(|p| p.id == *id));
        }
        let mut names = BTreeMap::<String, usize>::new();
        for pad in pads.values_mut() {
            pad.edition = pad.color_code.as_deref().and_then(gamepad::edition).map(str::to_owned);
            pad.name = pad.alias.clone().unwrap_or_else(|| pad.default_name());
            let n = names.entry(pad.name.clone()).or_default();
            *n += 1;
            if *n > 1 {
                pad.name.push_str(&format!(" {n}"));
            }
        }
        self.endpoints = endpoints;
        self.state = GamepadSnapshot {
            devices: pads.into_values().collect(),
            error:   self.config_error.clone(),
        };
        self.book = book;
    }

    fn refresh(&mut self, retry: bool) -> Result<()> {
        let endpoints = gamepad::scan(&self.endpoints, retry)?;
        let previous = self.book.clone();
        let mut next = previous.clone();
        if self.state.devices.is_empty() && self.config_error.is_none() {
            next.recover_xbox(&endpoints);
        }
        let retry_save = self.state.error.is_some();
        self.update(endpoints, next);
        if let Some(path) = &self.path
            && (previous != self.book || retry_save)
            && let Err(error) = platform::save_json(path.clone(), &self.book)
        {
            self.state.error = Some(format!("手柄配置保存失败。{error:#}"));
        }
        Ok(())
    }

    fn command(&mut self, generation: u64, command: GamepadCommand) -> Result<()> {
        if matches!(command, GamepadCommand::Refresh) {
            return self.refresh(true);
        }
        if let Some(error) = &self.config_error {
            bail!("{error}")
        }
        let mut book = self.book.clone();
        book.edit(&self.state, generation, command)?;
        let mut next = self.clone();
        next.update(self.endpoints.clone(), book);
        if let Some(path) = &self.path {
            platform::save_json(path.clone(), &next.book)?;
        }
        *self = next;
        Ok(())
    }
}

pub fn list() -> Result<GamepadSnapshot> {
    let mut devices = Devices::new(false);
    devices.refresh(false)?;
    Ok(devices.state)
}

pub fn start() -> Result<(GamepadQueue, watch::Receiver<GamepadSnapshot>, thread::JoinHandle<()>)> {
    let (queue, mut requests) = mpsc::channel::<Job<GamepadCommand, GamepadSnapshot>>(8);
    let (states, watcher) = watch::channel(GamepadSnapshot::default());
    let handle = thread::Builder::new().name("gamepads".into()).spawn(move || {
        let notifications = Notifications::register();
        let mut devices = Devices::new(true);
        let mut next = Instant::now();
        let mut hotplug = false;
        loop {
            if notifications.changed() {
                hotplug = true;
                next = Instant::now() + Duration::from_millis(150);
            }
            let reply = match requests.try_recv() {
                Ok((req, tx)) => {
                    let error = devices
                        .command(req.generation, req.command)
                        .err()
                        .map(|e| format!("{e:#}"));
                    Some((tx, Reply::new(req.id, devices.state.clone(), error)))
                },
                Err(mpsc::error::TryRecvError::Disconnected) => break,
                Err(_) if Instant::now() >= next => {
                    if let Err(error) = devices.refresh(hotplug) {
                        devices.state.error = Some(format!("刷新手柄失败。{error:#}"));
                    }
                    hotplug = false;
                    next = Instant::now() + Duration::from_secs(5);
                    None
                },
                Err(_) => {
                    thread::sleep(Duration::from_millis(50));
                    continue;
                },
            };
            states.send_if_modified(|s| {
                if *s == devices.state {
                    return false;
                }
                s.clone_from(&devices.state);
                true
            });
            if let Some((tx, value)) = reply {
                let _ = tx.send(value);
            }
        }
    })?;
    Ok((queue, watcher, handle))
}

#[cfg(test)]
#[path = "../tests/worker/gamepad.rs"]
mod tests;
