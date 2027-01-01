use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use device_core::buttons::{Action, Bindings, Board, Button};
use device_core::macros::Macro;
use device_core::profiles::{Edit, Library, Preset};
use device_core::{Connection, Setting, Snapshot};
use vendor_razer::{HeldButton, LocalKey, Mouse, check_released};

use super::{Device, platform, playback};
use crate::platform::Foreground;

pub(super) enum ProfileUpdate {
    Setting(Setting),
    Lighting,
    Power,
}

enum Activation {
    Manual,
    Automatic(Foreground),
    Restore,
    Store(u8),
}

#[derive(Default)]
pub(super) struct Switching {
    foreground: String,
    last_query: Option<(Foreground, Instant)>,
    pending: bool,
    release_pending: bool,
    resume_profile: Option<u32>,
    unavailable_since: Option<Instant>,
    key_down: bool,
    check_profile_binding: bool,
    discard_keys: bool,
}

impl Switching {
    fn reset_program(&mut self) {
        self.foreground.clear();
        self.last_query = None;
        self.unavailable_since = None;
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
            Activation::Automatic(_) | Activation::Restore | Activation::Store(_) => Ok(()),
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
        // 启动或切换中断后恢复配置时，不能打断新窗口的输入。
        self.release_pending = false;
        self.resume_profile.filter(|&id| library.profile(id).is_ok())
    }

    fn next_activation(
        &mut self,
        state: &Snapshot,
        now: Instant,
        detect: impl FnOnce() -> Option<Foreground>,
        read: impl FnOnce(Foreground) -> Option<String>,
    ) -> Option<(u32, Activation)> {
        if state.restoring_profile {
            self.resume_profile = state.library.manual;
        }
        if state.library.has_programs() {
            if let Some(target) = detect()
                && let Some(path) = self.query_path(target, now, read)
            {
                self.unavailable_since = None;
                let id = self.update(path, &state.library)?;
                if state.restoring_profile {
                    self.release_pending = false;
                }
                return Some((id, Activation::Automatic(target)));
            }
            // 登录时前台窗口可能尚未就绪，不能让不可读的进程一直阻塞恢复。
            if !state.restoring_profile
                || now.duration_since(*self.unavailable_since.get_or_insert(now)) < Duration::from_millis(500)
            {
                return None;
            }
        }
        if !state.restoring_profile {
            return None;
        }
        self.reset_program();
        Some((self.resume_profile?, Activation::Restore))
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

enum Destination<'a> {
    Local,
    Onboard(&'a mut dyn FnMut(&Macro) -> Result<u16>),
}

fn prepare_bindings(
    library: &Library,
    current: &Bindings,
    target: &Bindings,
    mut destination: Destination,
) -> Result<Bindings> {
    for (&button, &action) in target {
        ensure!(action != Action::MacroTrigger, "请从本地宏列表选择");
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
    }
    let mut mapped = current.clone();
    let mut macros = BTreeMap::new();
    for (&button, &action) in target {
        let action = if let Action::Macro(id) = action {
            if let std::collections::btree_map::Entry::Vacant(entry) = macros.entry(id) {
                let m = library.macro_by_id(id)?;
                entry.insert(match &mut destination {
                    Destination::Local => {
                        playback::local_steps(m)?;
                        Action::MacroTrigger
                    },
                    Destination::Onboard(install) => Action::OnboardMacro(install(m)?, m.playback),
                });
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
            self.state.restoring_profile = false;
            self.switching = Switching::default();
            self.lamps = Default::default();
            self.state.lights_hidden = false;
            self.state.preview_zone = None;
        }
        let changed = board.active != self.state.board.active || board.bindings != self.state.board.bindings;
        self.state.board = board;
        if std::mem::take(&mut self.switching.discard_keys) || changed {
            self.switching.key_down = false;
            if let Err(err) = self.player.stop() {
                self.state.error = Some(format!("停止本地宏失败 {err:#}"));
            }
            // 只在改绑或切槽时丢弃旧报告。hidapi 在 Windows 缓冲 64 包，另有一次在途读取。
            if self.has_macro_keys() || self.state.binding(Button::ScrollMode) == Some(Action::CycleLocalBack) {
                for _ in 0..=64 {
                    if !matches!(mouse.local_key(), Ok(Some(_))) {
                        break;
                    }
                }
            }
        }
        self.switching.check_profile_binding = true;
    }

    pub(super) fn has_macro_keys(&self) -> bool {
        self.state
            .board
            .bindings
            .values()
            .any(|&action| action == Action::MacroTrigger)
    }

    pub(super) fn check_local_keys(&mut self) -> Result<()> {
        let Some(mouse) = &self.mouse else { return Ok(()) };
        self.player.check()?;
        let cycle = self.state.binding(Button::ScrollMode) == Some(Action::CycleLocalBack);
        if !cycle && !self.has_macro_keys() {
            return Ok(());
        }
        if cycle && std::mem::take(&mut self.switching.check_profile_binding) {
            let slot = self.state.board.active.context("无法取得当前板载槽位")?;
            mouse.ensure_profile_key(slot)?;
        }
        loop {
            let key = match self.mouse.as_ref().context("鼠标未连接")?.local_key() {
                Ok(Some(key)) => key,
                Ok(None) => return Ok(()),
                Err(error) => {
                    self.player.stop()?;
                    return Err(error);
                },
            };
            if key != LocalKey::Released {
                platform::mark_input();
                if self.state.idle {
                    let slot = self.state.board.active;
                    self.refresh()?;
                    self.state.idle = false;
                    if slot != self.state.board.active {
                        return Ok(());
                    }
                }
            }
            match key {
                LocalKey::Profile => {
                    self.player.release()?;
                    self.switching.released(cycle);
                },
                LocalKey::Macro(slot, button) => {
                    self.switching.key_down = false;
                    if self.state.board.active != Some(slot) {
                        self.refresh_board();
                        return Ok(());
                    }
                    if let Some(Action::Macro(id)) = self.state.binding(button) {
                        let m = self.state.library.macro_by_id(id)?;
                        self.player.press(button, m, platform::send_macro_step)?;
                    }
                },
                LocalKey::Released => {
                    self.player.release()?;
                    if !self.switching.released(false) {
                        continue;
                    }
                    let Some(id) = self.state.library.previous_profile(self.state.current_profile) else {
                        return Ok(());
                    };
                    if self.state.lights_hidden {
                        let mouse = self.mouse.as_ref().context("鼠标未连接")?;
                        self.lamps.visibility(mouse, &mut self.state, 0)?;
                    }
                    return self.edit(self.state.library.revision, Edit::Activate(id));
                },
            }
        }
    }

    pub(super) fn check_program(&mut self) {
        if self.state.connection != Connection::Online
            || self.state.idle
            || self.state.lights_hidden
            || self.state.preview_zone.is_some()
            || self.state.board.active.is_none()
        {
            return;
        }

        if let Some((id, activation)) =
            self.switching
                .next_activation(&self.state, Instant::now(), Foreground::detect, Foreground::path)
            && Some(id) != self.state.current_profile
            && let Err(err) = self.activate(id, activation)
        {
            if err.is::<HeldButton>() {
                self.switching.pending = true;
            } else {
                if self.state.restoring_profile {
                    self.cancel_restore();
                }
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
        for &button in board.bindings.keys() {
            let action = self.state.binding(button).context("按键映射读取失败")?;
            if button == Button::Left || action == Action::Unknown {
                continue;
            }
            ensure!(
                action != Action::MacroTrigger,
                "{}的本地宏已丢失，请重新绑定",
                button.label()
            );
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
            Activation::Manual | Activation::Automatic(_) | Activation::Restore => None,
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
        if matches!(activation, Activation::Automatic(_) | Activation::Restore)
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
        if store.is_none_or(|slot| slot == active) {
            self.player.stop()?;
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
        let mut installed = None;
        for action in preset.bindings.values() {
            if let Action::OnboardMacro(id, _) = action {
                if installed.is_none() {
                    installed = Some(mouse.macro_ids()?);
                }
                ensure!(
                    installed.as_ref().is_some_and(|ids| ids.contains(id)),
                    "板载宏 #{id} 已不存在"
                );
            }
        }
        let mut still_current = || {
            if matches!(activation, Activation::Restore) {
                return !platform::switch_input_active();
            }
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
        if !still_current() {
            return Ok(());
        }
        let mut install = |m: &Macro| {
            mouse
                .install_macro(m)
                .with_context(|| format!("写入板载宏「{}」失败", m.name))
        };
        let destination = if store.is_some() {
            Destination::Onboard(&mut install)
        } else {
            Destination::Local
        };
        let mapped = prepare_bindings(&library, &original, &preset.bindings, destination)?;
        let mut prefs = self.state.preferences.clone();
        if store.is_none() {
            prefs.update_macro_triggers(slot, &preset.bindings);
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
        } else {
            prefs.update_macro_triggers(slot, &mapped);
        }
        prefs.validate()?;
        ensure!(mouse.active_slot()? == active, "板载槽已变化，请刷新");
        if !still_current() {
            return Ok(());
        }
        let old_lighting = self.state.lighting.clone();
        let mut applied = 0;
        let mut rebound = false;
        let mut relit = false;
        let triggers_changed = slot == active && self.state.preferences.macro_triggers != prefs.macro_triggers;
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
            if store.is_none()
                && let Some(lights) = &preset.lighting
                && Some(lights) != old_lighting.as_ref()
            {
                self.lamps.apply(mouse, &mut self.state, lights.clone())?;
                relit = true;
            }
            if prefs != self.state.preferences {
                platform::save(&prefs)?;
                self.state.preferences = prefs;
            }
            Ok(())
        })();
        self.switching.discard_keys = triggers_changed;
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
                    self.switching.resume_profile = self.switching.resume_profile.or(previous);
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

    fn cancel_restore(&mut self) {
        self.state.restoring_profile = false;
        self.switching.resume_profile = None;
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
        self.cancel_restore();
    }

    fn check_macro_bindings(&mut self, id: u32, replacement: Option<&Macro>) -> Result<()> {
        let mut bound = false;
        for (&slot, triggers) in &self.state.preferences.macro_triggers {
            for (&button, &macro_id) in triggers {
                if macro_id != id {
                    continue;
                }
                let Some(m) = replacement else {
                    bail!("槽位 {slot} 的{}仍在使用此宏，请先解除绑定", button.label());
                };
                button.validate_playback(m.playback)?;
                bound = true;
            }
        }
        if bound && let Some(m) = replacement {
            playback::local_steps(m)?;
            if self.player.playing(id) {
                self.player.stop()?;
            }
        }
        Ok(())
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
                ensure!(
                    self.state.binding(*button) == Some(*expected),
                    "按键映射已改变，请刷新"
                );
                ensure!(
                    !matches!(action, Action::OnboardMacro(..) | Action::MacroTrigger),
                    "请从本地宏列表选择"
                );
                ensure!(
                    *profile == self.state.current_profile,
                    "本地配置已切换，请重新绑定"
                );
                let updated = profile
                    .map(|_| self.state.library.edited(edit.clone(), None))
                    .transpose()?;
                let current = &self.state.board.bindings;
                let target = Bindings::from([(*button, *action)]);
                let next = prepare_bindings(&self.state.library, current, &target, Destination::Local)?;
                let mut prefs = self.state.preferences.clone();
                prefs.update_macro_triggers(*slot, &target);
                self.player.stop()?;
                ensure!(mouse.active_slot()? == *slot, "板载槽已切换，请刷新");
                let result = (|| -> Result<()> {
                    mouse.set_bindings(*slot, current, &next, platform::receiver_key_down, || false)?;
                    if prefs != self.state.preferences {
                        if let Err(error) = platform::save(&prefs) {
                            mouse
                                .set_bindings(*slot, &next, current, platform::receiver_key_down, || false)
                                .context("保存本地绑定失败，原按键未能还原")?;
                            return Err(error);
                        }
                        self.state.preferences = prefs;
                        self.switching.discard_keys = true;
                    }
                    Ok(())
                })();
                self.refresh_board();
                result?;
                self.cancel_restore();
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
                self.player.stop()?;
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
                result?;
                if self.state.preferences.macro_triggers.remove(slot).is_some() {
                    platform::save(&self.state.preferences).context("槽位已删除，清除本地宏绑定失败")?;
                }
                return Ok(());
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
        match &edit {
            Edit::SaveMacro(m) if m.id != 0 => self.check_macro_bindings(m.id, Some(m))?,
            Edit::DeleteMacro(id) => self.check_macro_bindings(*id, None)?,
            Edit::Activate(id) => self.activate(*id, Activation::Manual)?,
            _ => {},
        }
        platform::save_library(&next)?;
        if matches!(edit, Edit::SaveMacro(_) | Edit::DeleteMacro(_)) {
            // 保存本地宏无需访问鼠标。内容改变后，旧板载副本不再关联到本地版本。
            self.state.board.local_macros.retain(|_, id| {
                matches!(
                    (self.state.library.macro_by_id(*id), next.macro_by_id(*id)),
                    (Ok(old), Ok(new)) if old.sequence == new.sequence && old.playback == new.playback
                )
            });
        }
        if self.state.library.profiles.is_empty() && matches!(edit, Edit::Capture { .. }) {
            self.set_current_profile(next.manual);
        }
        self.state.library = Arc::new(next);
        if self.state.library.profiles.is_empty() {
            self.set_current_profile(None);
            self.cancel_restore();
        }
        if matches!(edit, Edit::Programs { .. } | Edit::Delete(_)) {
            if !self.state.library.has_programs() {
                self.switching.resume_profile = None;
            }
            self.switching.reset_program();
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/worker/profiles.rs"]
mod tests;
