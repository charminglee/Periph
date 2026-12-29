use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use device_core::{
    Connection, Setting,
    buttons::{Action, Bindings, Board, Button},
    profiles::{Edit, Library, Preset},
};
use vendor_razer::{HeldButton, Mouse, check_released};

use super::{Device, platform};
use crate::platform::Foreground;

pub(super) enum ProfileUpdate {
    Setting(Setting),
    Lighting,
    Power,
}

enum Activation {
    Manual,
    Automatic(Foreground),
    Store(u8),
}

#[derive(Default)]
pub(super) struct Switching {
    foreground: String,
    last_query: Option<(Foreground, Instant)>,
    pending: bool,
    release_pending: bool,
    interrupted_profile: Option<u32>,
    key_down: bool,
    check_profile_binding: bool,
}

impl Switching {
    fn reset_program(&mut self) {
        self.foreground.clear();
        self.last_query = None;
        self.pending = false;
        self.release_pending = false;
    }

    fn query_path(
        &mut self,
        target: Foreground,
        now: Instant,
        read: impl FnOnce(Foreground) -> Option<String>,
    ) -> Option<String> {

        if let Some((previous, at)) = self.last_query {

            // 前台稳定时仍定期核对路径，避免进程 ID 被复用后漏切。
            let interval = if self.pending || previous != target { 50 } else { 500 };

            if now.duration_since(at) < Duration::from_millis(interval) {

                return None;
            }
        }

        let path = read(target)?;

        self.last_query = Some((target, now));

        Some(path)
    }

    fn released(&mut self, down: bool) -> bool {
        std::mem::replace(&mut self.key_down, down) && !down
    }

    fn release_for_switch(&mut self, activation: &Activation, release: impl FnOnce() -> Result<()>) -> Result<()> {
        match activation {
            Activation::Manual => release(),
            // 重试时不能再次打断用户在新窗口按下的键。
            Activation::Automatic(_) if std::mem::take(&mut self.release_pending) => {
                let result = release();
                self.pending = result.is_err();
                result
            },
            Activation::Automatic(_) | Activation::Store(_) => Ok(()),
        }
    }

    fn confirm_program(
        &mut self,
        expected: Foreground,
        current: Option<Foreground>,
        path: Option<&str>,
        recent_input: bool,
    ) -> bool {

        if current == Some(expected) && path == Some(self.foreground.as_str()) {
            self.pending = recent_input;
            return !recent_input;
        }
        self.reset_program();
        false
    }

    fn update(&mut self, path: String, library: &Library) -> Option<u32> {
        if self.foreground != path {
            self.foreground = path;
            self.pending = true;
            self.release_pending = true;
            return None;
        }
        if !std::mem::take(&mut self.pending) {
            return None;
        }
        if let Some(id) = library.for_program(&self.foreground) {
            return Some(id);
        }
        // 未关联窗口只恢复上次被打断的配置，不能打断新窗口的输入。
        self.release_pending = false;
        self.interrupted_profile.filter(|&id| library.profile(id).is_ok())
    }
}

fn read_board(mouse: &Mouse, library: &Library) -> Board {
    let mut board = mouse.board();
    if !library.macros.is_empty() {
        for action in board.bindings.values() {
            if let Action::OnboardMacro(id, _) = *action
                && !board.local_macros.contains_key(&id)
                && let Ok(Some(local)) = mouse.local_macro(id, &library.macros)
            {
                board.local_macros.insert(id, local);
            }
        }
    }
    board
}

fn prepare_bindings(
    mouse: &Mouse,
    library: &Library,
    current: &Bindings,
    target: &Bindings,
) -> Result<Bindings> {
    let mut installed = None;
    for (&button, &action) in target {
        action.validate(button)?;
        let old = current
            .get(&button)
            .context("当前设备缺少配置中指定的按键")?;
        ensure!(
            *old != Action::Unknown,
            "{}的原功能无法识别",
            button.label()
        );
        if let Action::Macro(id) = action {
            button.validate_playback(library.macro_by_id(id)?.playback)?;
        }
        if let Action::OnboardMacro(id, _) = action {
            if installed.is_none() {
                installed = Some(mouse.macro_ids()?);
            }
            ensure!(
                installed.as_ref().is_some_and(|ids| ids.contains(&id)),
                "板载宏 #{id} 已不存在"
            );
        }
    }
    let mut mapped = current.clone();
    let mut macros = BTreeMap::new();
    for (&button, &action) in target {
        let action = if let Action::Macro(id) = action {
            if let std::collections::btree_map::Entry::Vacant(entry) = macros.entry(id) {
                let m = library.macro_by_id(id)?;
                entry.insert(Action::OnboardMacro(mouse.install_macro(m)?, m.playback));
            }
            macros[&id]
        } else {
            action
        };
        mapped.insert(button, action);
    }
    Ok(mapped)
}

fn setting_changes(
    current: &[Setting],
    target: &[Setting],
    board: bool,
) -> Result<Vec<(Setting, Setting)>> {
    use Setting::*;
    let mut changes = Vec::new();
    let stages_changed = target
        .iter()
        .any(|s| matches!(s, Stages(_)) && !current.contains(s));
    for new in target {
        if board && !matches!(new, Stages(_) | Dpi(_) | Brightness(_)) {
            continue;
        }
        let old = current
            .iter()
            .find(|old| std::mem::discriminant(*old) == std::mem::discriminant(new))
            .with_context(|| format!("无法读取 {new:?} 的原值"))?;
        if old != new || (matches!(new, Dpi(_)) && stages_changed) {
            changes.push((old.clone(), new.clone()));
        }
    }
    changes.sort_by_key(|(_, new)| match new {
        Stages(_) => 0,
        Dpi(_) => 1,
        _ => 2,
    });
    Ok(changes)
}

impl Device {
    pub(super) fn refresh_board(&mut self) {
        let Some(mouse) = &self.mouse else { return };
        let board = read_board(mouse, &self.state.library);
        if let (Some(old), Some(new)) = (self.state.board.active, board.active)
            && old != new
        {
            self.state.generation += 1;
            self.state.current_profile = None;
            self.switching.interrupted_profile = None;
            self.switching.reset_program();
            self.lamps = Default::default();
            self.state.lights_hidden = false;
            self.state.preview_zone = None;
        }
        let mode = board.bindings.get(&Button::ScrollMode);
        if mode == Some(&Action::CycleLocalBack)
            && (board.active != self.state.board.active
                || mode != self.state.board.bindings.get(&Button::ScrollMode))
        {
            // 只在改绑或切槽时丢弃旧报告。hidapi 在 Windows 缓冲 64 包，另有一次在途读取。
            self.switching.key_down = false;
            for _ in 0..=64 {
                if !matches!(mouse.profile_key_down(), Ok(Some(_))) {
                    break;
                }
            }
        }
        self.switching.check_profile_binding = true;
        self.state.board = board;
    }

    pub(super) fn check_profile_key(&mut self) -> Result<()> {
        let Some(mouse) = &self.mouse else {
            return Ok(());
        };
        let enabled =
            self.state.board.bindings.get(&Button::ScrollMode) == Some(&Action::CycleLocalBack);
        if !enabled {
            return Ok(());
        }
        if std::mem::take(&mut self.switching.check_profile_binding) {
            let slot = self.state.board.active.context("无法取得当前板载槽位")?;
            mouse.ensure_profile_key(slot)?;
        }
        while let Some(down) = mouse.profile_key_down()? {
            if !self.switching.released(down) {
                continue;
            }
            platform::mark_input();
            if self.state.idle {
                let slot = self.state.board.active;
                self.refresh()?;
                self.state.idle = false;
                if slot != self.state.board.active
                    || self.state.board.bindings.get(&Button::ScrollMode)
                        != Some(&Action::CycleLocalBack)
                {
                    return Ok(());
                }
            }
            let library = &self.state.library;
            let Some(id) = library.previous_profile(self.state.current_profile) else {
                return Ok(());
            };
            if self.state.lights_hidden {
                let mouse = self.mouse.as_ref().context("鼠标未连接")?;
                self.lamps.visibility(mouse, &mut self.state, 0)?;
            }
            return self.edit(self.state.library.revision, Edit::Activate(id));
        }
        Ok(())
    }

    pub(super) fn check_program(&mut self) {
        if self.state.connection != Connection::Online
            || self.state.idle
            || self.state.lights_hidden
            || self.state.preview_zone.is_some()
            || self.state.board.active.is_none()
            || !self.state.library.has_programs()
        {
            return;
        }

        if let Some(target) = Foreground::detect()
            && let Some(path) = self.switching.query_path(target, Instant::now(), Foreground::path)
            && let Some(id) = self.switching.update(path, &self.state.library)
            && Some(id) != self.state.current_profile
            && let Err(err) = self.activate(id, Activation::Automatic(target))
        {
            if err.is::<HeldButton>() {
                self.switching.pending = true;
            } else {
                self.state.error = Some(format!("自动切换失败 {err:#}"));
            }
        }
    }

    fn updated_profile(&self, update: ProfileUpdate) -> Result<Option<Library>> {
        let Some(id) = self.state.current_profile else {
            return Ok(None);
        };
        ensure!(self.state.library_error.is_none(), "本地配置读取失败，已停止写入");
        let library = &self.state.library;
        let profile = library.profile(id)?;
        let mut preset = profile.preset.clone();
        match update {
            ProfileUpdate::Lighting => preset.lighting.clone_from(&self.state.lighting),
            ProfileUpdate::Power => preset.power = Some(self.state.preferences.power()),
            ProfileUpdate::Setting(Setting::Dpi(_)) => return Ok(None),
            ProfileUpdate::Setting(setting) => {
                let mut replace = |value: Setting| {
                    let kind = std::mem::discriminant(&value);
                    if let Some(old) = preset.settings.iter_mut().find(|s| std::mem::discriminant(*s) == kind) {
                        *old = value;
                    } else {
                        preset.settings.push(value);
                    }
                };
                if let Setting::Stages(stages) = &setting {
                    stages.validate()?;
                    replace(Setting::Dpi(stages.values[stages.active]));
                    preset
                        .disabled_stages
                        .clone_from(&self.state.preferences.disabled_stages);
                }
                replace(setting);
            },
        }
        if preset == profile.preset {
            return Ok(None);
        }
        let edit = Edit::Capture {
            id:   Some(id),
            name: profile.name.clone(),
        };
        library.edited(edit, Some(preset)).map(Some)
    }

    pub(super) fn save_current(&mut self, update: ProfileUpdate) -> Result<()> {
        if let Some(next) = self.updated_profile(update)? {
            platform::save_library(&next).context("设置已应用，但当前配置保存失败")?;
            self.state.library = Arc::new(next);
        }
        Ok(())
    }

    fn capture(&mut self) -> Result<Preset> {
        self.refresh_board();
        self.refresh()?;
        ensure!(self.state.connection == Connection::Online, "鼠标未连接");
        let board = &self.state.board;
        if let Some(reason) = &board.error {
            bail!("按键映射未读全，无法保存配置。{reason}");
        }
        ensure!(
            !board.bindings.is_empty()
                && board.active == Some(self.mouse.as_ref().context("鼠标未连接")?.active_slot()?),
            "板载配置已变化，请刷新后重试"
        );
        let mut bindings = Bindings::new();
        for (&button, &action) in &board.bindings {
            if button == Button::Left || action == Action::Unknown {
                continue;
            }
            let action = self
                .state
                .library
                .linked_macro(board, action)
                .map_or(action, |m| Action::Macro(m.id));
            bindings.insert(button, action);
        }
        let mut values = self.state.values.clone();
        values.dpi = values.stages.as_ref().and_then(|s| s.values.get(s.active)).copied();
        Ok(Preset {
            settings: values.settings(),
            power: Some(self.state.preferences.power()),
            disabled_stages: self.state.preferences.disabled_stages.clone(),
            lighting: self.state.lighting.clone(),
            bindings,
        })
    }

    fn activate(&mut self, id: u32, activation: Activation) -> Result<()> {
        let store = match activation {
            Activation::Store(slot) => Some(slot),
            Activation::Manual | Activation::Automatic(_) => None,
        };
        let library = self.state.library.clone();
        let preset = &library.profile(id)?.preset;
        preset.validate(&library.macros)?;
        ensure!(
            !self.state.idle && !self.state.lights_hidden && self.state.preview_zone.is_none(),
            "请先唤醒鼠标并等待灯光预览结束"
        );
        let mouse = self.mouse.as_ref().context("鼠标未连接")?;
        let active = self.state.board.active.context("无法取得当前板载槽位")?;
        if matches!(activation, Activation::Automatic(_))
            && !self.switching.release_pending
            && platform::switch_input_active()
        {
            self.switching.pending = true;
            return Ok(());
        }
        ensure!(mouse.active_slot()? == active, "板载槽已变化，请刷新");
        if let Activation::Automatic(target) = activation {
            let path = target.path();
            if !self
                .switching
                .confirm_program(target, Foreground::detect(), path.as_deref(), false)
            {
                return Ok(());
            }
        }
        if self.state.current_profile != Some(id) {
            self.switching
                .release_for_switch(&activation, platform::release_receiver_keys)?;
        }
        if store.is_none_or(|slot| slot == active) {
            check_released(&self.state.board.bindings, &preset.bindings)?;
        }
        let current = if let Some(slot) = store {
            ensure!(mouse.slots()?.contains(&slot), "板载槽不存在");
            mouse.slot_settings(slot)?
        } else {
            mouse.refresh()?.settings()
        };
        let changes = setting_changes(&current, &preset.settings, store.is_some())?;
        let slot = store.unwrap_or(active);
        let mut original = Bindings::new();
        if !preset.bindings.is_empty() {
            original = mouse.bindings(slot)?;
        }
        if slot == active {
            check_released(&original, &preset.bindings)?;
        }
        let mut still_current = || {
            let Activation::Automatic(target) = activation else {
                return true;
            };
            let path = target.path();

            self.switching.confirm_program(
                target,
                Foreground::detect(),
                path.as_deref(),
                platform::switch_input_active(),
            )
        };
        // 准备按键时可能先安装板载宏，安装结束后还需在应用配置前再次确认。
        if !still_current() {
            return Ok(());
        }
        let mapped = prepare_bindings(mouse, &library, &original, &preset.bindings)?;
        let mut prefs = self.state.preferences.clone();
        if store.is_none() {
            prefs.disabled_stages.clone_from(&preset.disabled_stages);
            if let Some(power) = &preset.power {
                prefs.set_power(power);
            }
            if let Some(Setting::Brightness(v)) = preset
                .settings
                .iter()
                .find(|s| matches!(s, Setting::Brightness(1..)))
            {
                prefs.last_brightness = *v;
            }
            prefs.validate()?;
        }
        ensure!(mouse.active_slot()? == active, "板载槽已变化，请刷新");
        if !still_current() {
            return Ok(());
        }
        let old_lighting = self.state.lighting.clone();
        let mut applied = 0;
        let mut rebound = false;
        let mut relit = false;
        let result = (|| -> Result<()> {
            for (_, setting) in &changes {
                applied += 1;
                mouse.apply_at(setting, store)?;
            }

            if original != mapped {
                // 逐键读回也需要时间，窗口可能在这一批写完之前再次切换。
                mouse.set_bindings(slot, &original, &mapped, platform::receiver_key_down, || {
                    !still_current()
                })?;
                rebound = true;
            }
            if store.is_none() {
                if let Some(lights) = &preset.lighting
                    && Some(lights) != old_lighting.as_ref()
                {
                    self.lamps.apply(mouse, &mut self.state, lights.clone())?;
                    relit = true;
                }
                if prefs != self.state.preferences {
                    platform::save(&prefs)?;
                    self.state.preferences = prefs;
                }
            }
            Ok(())
        })();
        let mut restored = true;
        if result.is_err() {
            if relit {
                restored &= if let Some(lights) = old_lighting {
                    self.lamps.apply(mouse, &mut self.state, lights).is_ok()
                } else {
                    self.lamps.restore(mouse).is_ok()
                };
            }
            if rebound {
                restored &= mouse
                    .set_bindings(slot, &mapped, &original, platform::receiver_key_down, || false)
                    .is_ok();
            }
            for (old, _) in changes.iter().take(applied) {
                restored &= mouse.apply_at(old, store).is_ok();
            }
            // 写入档位表时设备也会切换当前 DPI。
            if applied == 1
                && matches!(changes[0].1, Setting::Stages(_))
                && let Some(old) = current.iter().find(|s| matches!(s, Setting::Dpi(_)))
            {
                restored &= mouse.apply_at(old, store).is_ok();
            }
        }
        self.refresh_board();
        self.refresh()?;

        if let Err(err) = result {
            if !restored {
                self.set_current_profile(None);
                bail!("部分设置未能还原，请核对鼠标。{err:#}");
            }
            if slot == active
                && self.state.board.active == Some(active)
                && !original.is_empty()
                && self.state.board.bindings != original
            {
                let previous = self.state.current_profile;
                self.set_current_profile(None);
                if matches!(activation, Activation::Automatic(_)) && err.is::<HeldButton>() {
                    self.switching.interrupted_profile = self.switching.interrupted_profile.or(previous);
                }
            }
            return Err(err);
        }
        ensure!(
            self.state.board.active == Some(active),
            "板载槽已变化，请刷新核对"
        );

        if slot == active {

            self.finish_activation(id, activation);
        }

        Ok(())
    }

    fn set_current_profile(&mut self, id: Option<u32>) {
        if self.state.current_profile != id {
            self.state.generation += 1;
            self.state.current_profile = id;
        }
    }

    fn finish_activation(&mut self, id: u32, activation: Activation) {
        if matches!(activation, Activation::Manual) {
            self.switching.pending = false;
        }
        self.set_current_profile((!matches!(activation, Activation::Store(_))).then_some(id));
        self.switching.interrupted_profile = None;
    }

    pub(super) fn edit(&mut self, revision: u32, edit: Edit) -> Result<()> {
        ensure!(
            self.state.library_error.is_none(),
            "本地配置读取失败，已停止写入"
        );
        ensure!(
            revision == self.state.library.revision,
            "本地配置已更新，请刷新后重试"
        );
        let mut capture = None;
        match &edit {
            Edit::Assign {
                profile,
                slot,
                button,
                expected,
                action,
            } => {
                let mouse = self.mouse.as_ref().context("鼠标未连接")?;
                ensure!(
                    self.state.board.active == Some(*slot) && mouse.active_slot()? == *slot,
                    "当前板载槽已切换"
                );
                let current = &self.state.board.bindings;
                ensure!(
                    current.get(button) == Some(expected),
                    "按键映射已改变，请刷新"
                );
                ensure!(
                    !matches!(action, Action::OnboardMacro(..)),
                    "请从本地宏列表选择"
                );
                ensure!(
                    *profile == self.state.current_profile,
                    "本地配置已切换，请重新绑定"
                );
                let updated = profile
                    .map(|_| self.state.library.edited(edit.clone(), None))
                    .transpose()?;
                let next = prepare_bindings(
                    mouse,
                    &self.state.library,
                    current,
                    &Bindings::from([(*button, *action)]),
                )?;
                ensure!(mouse.active_slot()? == *slot, "板载槽已切换，请刷新");
                let result = mouse.set_bindings(*slot, current, &next, platform::receiver_key_down, || false);
                self.refresh_board();
                result?;
                self.switching.interrupted_profile = None;
                ensure!(
                    self.state.board.active == Some(*slot)
                        && self.state.board.bindings.get(button) == next.get(button),
                    "按键读回不一致"
                );
                if let Some(library) = updated {
                    platform::save_library(&library)
                        .context("按键已写入鼠标，但本地配置保存失败，请重新绑定")?;
                    self.state.library = Arc::new(library);
                }
                return Ok(());
            }
            Edit::CleanMacros => {
                let mouse = self.mouse.as_ref().context("鼠标未连接")?;
                let reserved: Vec<_> = self
                    .state
                    .library
                    .profiles
                    .iter()
                    .flat_map(|p| p.preset.bindings.values())
                    .filter_map(|a| match a {
                        Action::OnboardMacro(id, _) => Some(*id),
                        _ => None,
                    })
                    .collect();
                let result = mouse.clean_macros(&reserved);
                self.refresh_board();
                return result;
            }
            Edit::SelectSlot(slot) => {
                let mouse = self.mouse.as_ref().context("鼠标未连接")?;
                self.lamps.restore(mouse)?;
                self.state.lights_hidden = false;
                self.state.preview_zone = None;
                let result = mouse.select_slot(*slot, platform::release_receiver_keys);
                self.refresh_board();
                self.refresh()?;
                return result;
            }
            Edit::StoreSlot { id, slot } => return self.activate(*id, Activation::Store(*slot)),
            Edit::CreateSlot { id, slot } => {
                let mouse = self.mouse.as_ref().context("鼠标未连接")?;
                let p = self.state.library.profile(*id)?;
                ensure!(
                    !self.state.idle
                        && !self.state.lights_hidden
                        && self.state.preview_zone.is_none(),
                    "请先唤醒鼠标并等待灯光预览结束"
                );
                mouse.create_slot(*slot, p)?;
                let result = self.activate(*id, Activation::Store(*slot));
                if result.is_err()
                    && let Some(mouse) = &self.mouse
                {
                    let rollback = mouse.remove_slot(*slot);
                    self.refresh_board();
                    rollback.context("未能撤销本次新增的板载槽位")?;
                }
                return result;
            }
            Edit::RemoveSlot(slot) => {
                let mouse = self.mouse.as_ref().context("鼠标未连接")?;
                let result = mouse.remove_slot(*slot);
                self.refresh_board();
                return result;
            }
            Edit::Capture { .. } => capture = Some(self.capture()?),
            Edit::Delete(id)
                if self.state.current_profile == Some(*id)
                    && self.state.library.profiles.len() > 1 =>
            {
                bail!("请先切换到其他配置")
            }
            _ => {}
        }
        let next = self.state.library.edited(edit.clone(), capture)?;
        if let Edit::Activate(id) = edit {
            self.activate(id, Activation::Manual)?;
        }
        platform::save_library(&next)?;
        if self.state.library.profiles.is_empty() && matches!(edit, Edit::Capture { .. }) {
            self.set_current_profile(next.manual);
        }
        self.state.library = Arc::new(next);
        if self.state.library.profiles.is_empty() {
            self.set_current_profile(None);
        }
        if matches!(edit, Edit::Programs { .. } | Edit::Delete(_)) {
            if !self.state.library.has_programs() {
                self.switching.interrupted_profile = None;
            }
            self.switching.reset_program();
        }
        if matches!(edit, Edit::SaveMacro(_) | Edit::DeleteMacro(_))
            && self
                .state
                .board
                .bindings
                .values()
                .any(|a| matches!(a, Action::OnboardMacro(..)))
        {
            self.refresh_board();
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/worker/profiles.rs"]
mod tests;
