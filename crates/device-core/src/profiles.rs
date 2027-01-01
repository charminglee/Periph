use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use anyhow::{Context, Result, ensure};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

use crate::buttons::{Action, Bindings, Board, Button};
use crate::lighting::Lighting;
use crate::macros::{Macro, parse_sequence};
use crate::{DisabledStage, Preferences, Readings, Setting};

pub const MAX_PROGRAMS: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Power {
    pub low_alert:   u8,
    pub full_alert:  bool,
    pub display_off: bool,
    pub lights_idle: u8,
}

impl Preferences {
    pub fn power(&self) -> Power {
        Power {
            low_alert:   self.low_alert,
            full_alert:  self.full_alert,
            display_off: self.display_off,
            lights_idle: self.lights_idle,
        }
    }

    pub fn set_power(&mut self, power: &Power) {
        self.low_alert = power.low_alert;
        self.full_alert = power.full_alert;
        self.display_off = power.display_off;
        self.lights_idle = power.lights_idle;
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Preset {
    pub settings:        Vec<Setting>,
    pub disabled_stages: Vec<DisabledStage>,
    pub lighting:        Option<Lighting>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power:           Option<Power>,
    pub bindings:        Bindings,
}

impl Readings {
    pub fn settings(&self) -> Vec<Setting> {
        use Setting::*;
        [
            self.stages.clone().map(Stages),
            self.dpi.map(Dpi),
            self.polling.map(Polling),
            self.free_spin.map(FreeSpin),
            self.smart.map(Smart),
            self.acceleration.map(Acceleration),
            self.smart_level.map(SmartLevel),
            self.acceleration_level.map(AccelerationLevel),
            self.brightness.map(Brightness),
            self.dimming.clone().map(Dimming),
            self.sleep_minutes.map(Sleep),
            self.low_power.map(LowPower),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

impl Preset {
    fn check_replacement(&self, next: &Self) -> Result<()> {
        for button in self.bindings.keys() {
            ensure!(
                next.bindings.contains_key(button),
                "未能读取{}的映射，已保留原配置",
                button.label()
            );
        }
        ensure!(
            self.settings.iter().all(|old| next
                .settings
                .iter()
                .any(|new| std::mem::discriminant(old) == std::mem::discriminant(new)))
                && (self.lighting.is_none() || next.lighting.is_some()),
            "部分设置未读到，已保留原配置，请刷新后重试"
        );
        Ok(())
    }

    pub fn validate(&self, macros: &[Macro]) -> Result<()> {
        ensure!(
            !self.settings.is_empty() || !self.bindings.is_empty() || self.lighting.is_some(),
            "没有可保存的鼠标设置"
        );
        let mut seen = HashSet::new();
        for setting in &self.settings {
            ensure!(
                seen.insert(std::mem::discriminant(setting)),
                "配置中存在重复设置"
            );
            setting.validate()?;
            if let Setting::Stages(stages) = setting {
                ensure!(
                    stages.values.len() + self.disabled_stages.len() <= 5,
                    "配置的 DPI 档位超过五档"
                );
            }
        }
        let mut prefs = Preferences {
            disabled_stages: self.disabled_stages.clone(),
            ..Default::default()
        };
        if let Some(power) = &self.power {
            prefs.set_power(power);
        }
        prefs.validate()?;
        if let Some(lights) = &self.lighting {
            lights.validate()?;
        }
        for (&button, &action) in &self.bindings {
            ensure!(action != Action::MacroTrigger, "配置中缺少本地宏编号");
            action.validate(button)?;
            if let Action::Macro(id) = action {
                let m = macros
                    .iter()
                    .find(|m| m.id == id)
                    .context("配置引用的宏不存在")?;
                button.validate_playback(m.playback)?;
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub id: u32,
    pub name: String,
    pub programs: Vec<String>,
    pub preset: Preset,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Library {
    pub revision: u32,
    pub profiles: Vec<Profile>,
    pub macros: Vec<Macro>,
    pub manual: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Edit {
    SaveMacro(Macro),
    DeleteMacro(u32),
    CleanMacros,
    Capture {
        id: Option<u32>,
        name: String,
    },
    Duplicate {
        id: u32,
        name: String,
    },
    Rename {
        id: u32,
        name: String,
    },
    Programs {
        id: u32,
        programs: Vec<String>,
    },
    Delete(u32),
    Activate(u32),
    Assign {
        profile: Option<u32>,
        slot: u8,
        button: Button,
        expected: Action,
        action: Action,
    },
    SelectSlot(u8),
    CreateSlot {
        id: u32,
        slot: u8,
    },
    RemoveSlot(u8),
    StoreSlot {
        id: u32,
        slot: u8,
    },
}

fn check_name(name: &str) -> Result<()> {
    ensure!(
        !name.is_empty()
            && name.trim() == name
            && name.len() <= 96
            && !name.chars().any(char::is_control),
        "请填写名称，最多 96 字节"
    );
    Ok(())
}

fn program_path(s: &str) -> String {
    s.trim().trim_matches('"').replace('/', "\\")
}

fn program_regex(pattern: &str) -> Result<Regex> {
    let pattern = pattern.trim();
    ensure!(!pattern.is_empty(), "请在 re: 后填写正则表达式");
    ensure!(
        pattern.len() <= 1024 && !pattern.chars().any(char::is_control),
        "正则表达式过长或含有控制字符"
    );
    RegexBuilder::new(pattern)
        .case_insensitive(true)
        .size_limit(1024 * 1024)
        .build()
        .map_err(|e| {
            let detail = e.to_string();
            anyhow::anyhow!(
                "正则表达式无效（{}）",
                detail
                    .lines()
                    .last()
                    .unwrap_or_default()
                    .trim_start_matches("error: ")
            )
        })
}

pub fn program_key(entry: &str) -> Result<String> {
    if let Some(pattern) = entry.strip_prefix("re:") {
        program_regex(pattern)?;
        return Ok(format!("re:{}", pattern.trim()));
    }
    let name = program_path(entry).to_lowercase();
    ensure!(
        name.len() <= 1024
            && name.ends_with(".exe")
            && name.rsplit('\\').next().is_some_and(|n| n.len() > 4)
            && !name.contains(['*', '?', '"'])
            && !name.chars().any(char::is_control)
            && (!name.contains('\\') || std::path::Path::new(&name).is_absolute()),
        "请填写 .exe 文件名、完整路径或以 re: 开头的正则表达式"
    );
    Ok(name)
}

pub fn versioned_program(path: &str) -> Option<String> {
    static VERSION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\\(?:WindowsApps\\[^\\_]+_|app-)([0-9]+(?:\.[0-9]+)+)(?:_[^\\]+)?\\").unwrap()
    });
    let version = VERSION.captures(path)?.get(1)?;
    let prefix = regex::escape(&path[..version.start()]);
    let suffix = regex::escape(&path[version.end()..]);
    Some(format!(r"re:^{prefix}[0-9]+(?:\.[0-9]+)+{suffix}$"))
}

pub fn parse_programs(text: &str) -> Result<Vec<String>> {
    let mut programs = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let mut entry = line.trim();
        if !entry.starts_with("re:") {
            entry = entry.trim_matches('"');
        }
        if !entry.is_empty() {
            program_key(entry).map_err(|e| anyhow::anyhow!("第 {} 行，{e}", i + 1))?;
            programs.push(entry.to_owned());
        }
    }
    Ok(programs)
}

impl Library {
    pub fn profile(&self, id: u32) -> Result<&Profile> {
        self.profiles
            .iter()
            .find(|p| p.id == id)
            .context("配置不存在，请刷新")
    }

    pub fn macro_by_id(&self, id: u32) -> Result<&Macro> {
        self.macros
            .iter()
            .find(|m| m.id == id)
            .context("宏不存在，请刷新")
    }

    pub fn linked_macro(&self, board: &Board, action: Action) -> Option<&Macro> {
        if let Action::Macro(id) = action {
            return self.macro_by_id(id).ok();
        }
        let Action::OnboardMacro(id, mode) = action else {
            return None;
        };
        let local = board.local_macros.get(&id)?;
        self.macros
            .iter()
            .find(|m| m.id == *local && m.playback == mode)
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.profiles.len() <= 64 && self.macros.len() <= 128,
            "最多保存 64 个配置和 128 个宏"
        );
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        let mut programs = HashMap::new();
        for m in &self.macros {
            ensure!(
                m.id != 0 && m.id <= self.revision && ids.insert(m.id),
                "宏编号无效"
            );
            check_name(&m.name)?;
            ensure!(names.insert(m.name.to_lowercase()), "宏名称重复");
            m.playback.validate()?;
            parse_sequence(&m.sequence)?;
        }
        names.clear();
        for profile in &self.profiles {
            ensure!(
                profile.id != 0 && profile.id <= self.revision && ids.insert(profile.id),
                "配置编号无效"
            );
            check_name(&profile.name)?;
            ensure!(names.insert(profile.name.to_lowercase()), "配置名称重复");
            ensure!(
                profile.programs.len() <= MAX_PROGRAMS,
                "每个配置最多关联 {MAX_PROGRAMS} 个程序"
            );
            for (i, entry) in profile.programs.iter().enumerate() {
                let line = i + 1;
                let key = program_key(entry)
                    .map_err(|e| anyhow::anyhow!("「{}」第 {line} 行，{e}", profile.name))?;
                if let Some((other, row)) = programs.insert(key, (&profile.name, line)) {
                    anyhow::bail!(
                        "「{other}」第 {row} 行与「{}」第 {line} 行重复",
                        profile.name
                    );
                }
            }
            profile
                .preset
                .validate(&self.macros)
                .with_context(|| format!("配置「{}」无效", profile.name))?;
        }
        if let Some(id) = self.manual {
            self.profile(id)?;
        } else {
            ensure!(self.profiles.is_empty(), "缺少手动配置");
        }
        Ok(())
    }

    pub fn previous_profile(&self, current: Option<u32>) -> Option<u32> {
        if self.profiles.len() < 2 {
            return None;
        }
        let id = current.or(self.manual)?;
        let index = self.profiles.iter().position(|p| p.id == id)?;
        let prev = index.checked_sub(1).unwrap_or(self.profiles.len() - 1);
        Some(self.profiles[prev].id)
    }

    pub fn has_programs(&self) -> bool {
        self.profiles.iter().any(|p| !p.programs.is_empty())
    }

    pub fn for_program(&self, path: &str) -> Option<u32> {
        let path = program_path(path);
        let full = path.to_lowercase();
        let exe = full.rsplit('\\').next().filter(|name| !name.is_empty())?;
        let mut filename = None;
        for p in &self.profiles {
            for entry in &p.programs {
                if entry.starts_with("re:") {
                    continue;
                }
                let name = program_path(entry).to_lowercase();
                if name == full {
                    return Some(p.id);
                }
                if name == exe {
                    filename = Some(p.id);
                }
            }
        }
        self.profiles
            .iter()
            .find(|p| {
                p.programs
                    .iter()
                    .filter_map(|s| s.strip_prefix("re:"))
                    .any(|pattern| program_regex(pattern).is_ok_and(|re| re.is_match(&path)))
            })
            .map(|p| p.id)
            .or(filename)
    }

    pub fn edited(&self, edit: Edit, capture: Option<Preset>) -> Result<Self> {
        let mut next = self.clone();
        next.revision = self.revision.checked_add(1).context("配置版本号溢出")?;
        let new_id = next.revision;
        match edit {
            Edit::SaveMacro(mut m) => {
                if m.id == 0 {
                    m.id = new_id;
                    next.macros.push(m);
                } else {
                    let target = next
                        .macros
                        .iter_mut()
                        .find(|old| old.id == m.id)
                        .context("要修改的宏不存在")?;
                    *target = m;
                }
            }
            Edit::DeleteMacro(id) => {
                self.macro_by_id(id)?;
                for p in &self.profiles {
                    ensure!(
                        !p.preset.bindings.values().any(|a| *a == Action::Macro(id)),
                        "配置「{}」仍在使用此宏",
                        p.name
                    );
                }
                next.macros.retain(|m| m.id != id);
            }
            Edit::Capture { id, name } => {
                let preset = capture.context("没有可用的设备快照")?;
                if let Some(id) = id {
                    let p = next
                        .profiles
                        .iter_mut()
                        .find(|p| p.id == id)
                        .context("要更新的配置不存在")?;
                    p.preset.check_replacement(&preset)?;
                    p.name = name;
                    p.preset = preset;
                } else {
                    next.profiles.push(Profile {
                        id: new_id,
                        name,
                        programs: vec![],
                        preset,
                    });
                    next.manual.get_or_insert(new_id);
                }
            }
            Edit::Duplicate { id, name } => {
                let preset = self.profile(id)?.preset.clone();
                next.profiles.push(Profile {
                    id: new_id,
                    name,
                    programs: vec![],
                    preset,
                });
            }
            Edit::Rename { id, name } => {
                next.profiles
                    .iter_mut()
                    .find(|p| p.id == id)
                    .context("配置不存在")?
                    .name = name;
            }
            Edit::Programs { id, programs } => {
                next.profiles
                    .iter_mut()
                    .find(|p| p.id == id)
                    .context("配置不存在")?
                    .programs = programs;
            }
            Edit::Delete(id) => {
                self.profile(id)?;
                ensure!(
                    self.manual != Some(id) || self.profiles.len() == 1,
                    "请先切换到其他手动配置"
                );
                next.profiles.retain(|p| p.id != id);
                if next.profiles.is_empty() {
                    next.manual = None;
                }
            }
            Edit::Assign {
                profile: Some(id),
                button,
                action,
                ..
            } => {
                let profile = next
                    .profiles
                    .iter_mut()
                    .find(|p| p.id == id)
                    .context("配置不存在")?;
                profile.preset.bindings.insert(button, action);
            }
            Edit::Activate(id) => {
                self.profile(id)?;
                next.manual = Some(id);
            }
            _ => anyhow::bail!("非本地配置操作"),
        }
        next.validate()?;
        Ok(next)
    }
}
