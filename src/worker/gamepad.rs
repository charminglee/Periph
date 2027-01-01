use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use std::{fs, thread};

use anyhow::{Context, Result, bail, ensure};
use device_core::gamepad::{Gamepad, GamepadCommand, GamepadSnapshot, Model, Transport};
use device_core::{Connection, timestamp};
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
    color_code:   Option<String>,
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
        }
        Ok(book)
    }

    fn fingerprint(&self, ep: &Endpoint) -> Option<String> {
        let identity = ep.identity.as_ref()?;
        let mut hash = Sha256::new();
        hash.update(self.salt);
        hash.update(serde_json::to_vec(&ep.pad.model).ok()?);
        hash.update(identity);
        Some(format!("{:x}", hash.finalize()))
    }

    fn register(&mut self, pad: &Gamepad, key: String) -> u64 {
        if let Some(record) = self
            .records
            .iter_mut()
            .find(|r| r.model == pad.model && (r.key == key || r.other.as_ref() == Some(&key)))
        {
            if record.key != key {
                std::mem::swap(&mut record.key, record.other.as_mut().unwrap());
            }
            if pad.color_code.is_some() {
                record.color_code.clone_from(&pad.color_code);
            }
            if pad.product_name.is_some() {
                record.product_name.clone_from(&pad.product_name);
            }
            if pad.firmware.is_some() {
                record.firmware.clone_from(&pad.firmware);
            }
            record.transport = pad.transport;
            return record.id;
        }
        let id = self.next;
        self.next += 1;
        self.records.push(Record {
            id,
            model: pad.model,
            product_name: pad.product_name.clone(),
            firmware: pad.firmware.clone(),
            transport: pad.transport,
            key,
            other: None,
            alias: None,
            color_code: pad.color_code.clone(),
        });
        id
    }

    fn edit(&mut self, state: &GamepadSnapshot, generation: u64, command: GamepadCommand) -> Result<()> {
        use GamepadCommand::*;
        let id = match &command {
            Refresh => return Ok(()),
            Rename { id, .. } | Link { id, .. } | Unlink { id } => *id,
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
            .context("临时手柄无法保存关联或名称")?;
        match command {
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
            },
            Unlink { .. } => {
                ensure!(self.records[index].other.take().is_some(), "手柄没有关联");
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
        let keys: Vec<_> = endpoints.iter().map(|ep| book.fingerprint(ep)).collect();
        let mut pads = BTreeMap::new();
        for (i, ep) in endpoints.iter().enumerate() {
            let mut pad = ep.pad.clone();
            let old = self.endpoints.iter().find(|e| {
                e.pad.path == pad.path
                    && e.arrival == ep.arrival
                    && e.pad.container == pad.container
                    && e.identity == ep.identity
            });
            let conflict = keys[i].is_some()
                && keys
                    .iter()
                    .enumerate()
                    .any(|(j, k)| j != i && keys[i] == *k && endpoints[j].pad.transport == pad.transport);
            if let Some(key) = keys[i].clone().filter(|_| !conflict && self.config_error.is_none()) {
                // USB 排在蓝牙前面。切换时两条有效连接重叠，只保留一份读数。
                if book
                    .records
                    .iter()
                    .any(|r| pads.contains_key(&r.id) && (r.key == key || r.other.as_ref() == Some(&key)))
                {
                    continue;
                }
                pad.id = book.register(&pad, key);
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
            if pad.model.is_sony() && pad.connection == Connection::Online && pad.transport == Transport::Bluetooth {
                pad.firmware.clone_from(&record.firmware);
            }
            pad.alias.clone_from(&record.alias);
            pad.linked = record.other.is_some();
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
        let retry_save = self.state.error.is_some();
        self.update(endpoints, previous.clone());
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
