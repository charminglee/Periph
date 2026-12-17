use super::{Device, platform};
use anyhow::{Context, Result, bail, ensure};
use device_core::{
    Connection, Setting,
    buttons::{Action, Bindings, Board, Button},
    profiles::{Edit, Library, Preset},
};
use std::{collections::BTreeMap, sync::Arc};
use vendor_razer::Mouse;

#[derive(Default)]
pub(super) struct Switching {
    foreground: String,
    pending: bool,
    key_down: bool,
}

impl Switching {
    fn released(&mut self, down: bool) -> bool {
        std::mem::replace(&mut self.key_down, down) && !down
    }

    fn update(&mut self, path: String, library: &Library) -> Option<u32> {
        if self.foreground != path {
            self.foreground = path;
            self.pending = true;
            return None;
        }
        if !std::mem::take(&mut self.pending) {
            return None;
        }
        library.for_program(&self.foreground)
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
            self.switching = Switching::default();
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
        self.state.board = board;
    }

    pub(super) fn check_profile_key(&mut self) -> Result<()> {
        let Some(mouse) = &self.mouse else {
            return Ok(());
        };
        if self.state.board.bindings.get(&Button::ScrollMode) != Some(&Action::CycleLocalBack) {
            self.switching.key_down = false;
            return Ok(());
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
            self.switching.pending = false;
            return self.edit(self.state.library.revision, Edit::Activate(id));
        }
        Ok(())
    }

    pub(super) fn check_program(&mut self) {
        if self.state.connection != Connection::Online
            || self.state.idle
            || self.state.lights_hidden
            || self.state.preview_zone.is_some()
            || self.state.library.automatic_slot.is_none()
            || self.state.library.automatic_slot != self.state.board.active
        {
            return;
        }
        if let Some(path) = platform::foreground_program()
            && let Some(id) = self.switching.update(path, &self.state.library)
            && Some(id) != self.state.current_profile
            && let Err(err) = self.activate(id, None)
        {
            self.state.error = Some(format!("自动切换失败 {err:#}"));
        }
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
        Ok(Preset {
            settings: self.state.values.settings(),
            disabled_stages: self.state.preferences.disabled_stages.clone(),
            lighting: self.state.lighting.clone(),
            bindings,
        })
    }

    fn activate(&mut self, id: u32, store: Option<u8>) -> Result<()> {
        let library = self.state.library.clone();
        let preset = &library.profile(id)?.preset;
        preset.validate(&library.macros)?;
        ensure!(
            !self.state.idle && !self.state.lights_hidden && self.state.preview_zone.is_none(),
            "请先唤醒鼠标并等待灯光预览结束"
        );
        let mouse = self.mouse.as_ref().context("鼠标未连接")?;
        let active = self.state.board.active.context("无法取得当前板载槽位")?;
        ensure!(mouse.active_slot()? == active, "板载槽已变化，请刷新");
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
        let mapped = prepare_bindings(mouse, &library, &original, &preset.bindings)?;
        let mut prefs = self.state.preferences.clone();
        if store.is_none() {
            prefs.disabled_stages.clone_from(&preset.disabled_stages);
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
                mouse.set_bindings(slot, &original, &mapped)?;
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
                restored &= mouse.set_bindings(slot, &mapped, &original).is_ok();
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
        if !restored {
            self.state.current_profile = None;
            return result.context("部分设置未能还原，请核对鼠标");
        }
        result?;
        ensure!(
            self.state.board.active == Some(active),
            "板载槽已变化，请刷新核对"
        );
        if store.is_none() {
            self.state.current_profile = Some(id);
        } else if store == Some(active) {
            self.state.current_profile = None;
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
                let next = prepare_bindings(
                    mouse,
                    &self.state.library,
                    current,
                    &Bindings::from([(*button, *action)]),
                )?;
                ensure!(mouse.active_slot()? == *slot, "板载槽已切换，请刷新");
                let result = mouse.set_bindings(*slot, current, &next);
                self.refresh_board();
                result?;
                ensure!(
                    self.state.board.bindings.get(button) == next.get(button),
                    "按键读回不一致"
                );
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
                let result = mouse.select_slot(*slot);
                self.refresh_board();
                self.refresh()?;
                return result;
            }
            Edit::StoreSlot { id, slot } => return self.activate(*id, Some(*slot)),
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
                let result = self.activate(*id, Some(*slot));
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
                ensure!(
                    self.state.library.automatic_slot != Some(*slot),
                    "请先关闭该槽位的自动切换"
                );
                let mouse = self.mouse.as_ref().context("鼠标未连接")?;
                let result = mouse.remove_slot(*slot);
                self.refresh_board();
                return result;
            }
            Edit::Automatic(Some(slot)) => {
                let mouse = self.mouse.as_ref().context("鼠标未连接")?;
                ensure!(
                    self.state.board.active == Some(*slot) && mouse.active_slot()? == *slot,
                    "开启自动切换前请刷新板载槽位"
                );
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
            self.activate(id, None)?;
        } else if let Edit::Automatic(None) = edit
            && self.state.library.automatic_slot == self.state.board.active
            && let Some(id) = next.manual
            && self.state.connection == Connection::Online
            && self.state.current_profile != Some(id)
        {
            self.activate(id, None)?;
        }
        platform::save_library(&next)?;
        if self.state.library.profiles.is_empty() && matches!(edit, Edit::Capture { .. }) {
            self.state.current_profile = next.manual;
        }
        self.state.library = Arc::new(next);
        if self.state.library.profiles.is_empty() {
            self.state.current_profile = None;
        }
        if matches!(
            edit,
            Edit::Programs { .. } | Edit::Automatic(_) | Edit::Delete(_)
        ) {
            self.switching = Switching::default();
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
mod tests {
    use super::*;
    use device_core::{Dpi, Stages, profiles::Profile};

    #[test]
    fn profile_key_switches_only_on_release() {
        let mut switching = Switching::default();
        let releases: Vec<_> = [false, true, true, true, false, false, true, false]
            .into_iter()
            .enumerate()
            .filter_map(|(i, down)| switching.released(down).then_some(i))
            .collect();
        assert_eq!(releases, [4, 7]);
    }

    #[test]
    fn foreground_must_be_stable_and_switches_only_once() {
        let lib = Library {
            automatic_slot: Some(1),
            manual: Some(1),
            profiles: vec![Profile {
                id: 2,
                name: "工作".into(),
                programs: vec!["edit.exe".into()],
                preset: Preset::default(),
            }],
            ..Default::default()
        };
        let mut switch = Switching::default();
        for (app, want) in [
            ("edit.exe", None),
            ("edit.exe", Some(2)),
            ("edit.exe", None),
            ("taskmgr.exe", None),
            ("edit.exe", None),
            ("edit.exe", Some(2)),
            ("calc.exe", None),
            ("calc.exe", Some(1)),
            ("calc.exe", None),
        ] {
            assert_eq!(switch.update(app.into(), &lib), want);
        }
    }

    #[test]
    fn board_subset_skips_global_settings_and_unchanged_values() {
        use Setting::*;
        let current = [Brightness(40), Polling(500), Sleep(5)];
        let target = [Brightness(40), Polling(125), Sleep(5)];
        assert_eq!(
            setting_changes(&current, &target, false).unwrap(),
            [(Polling(500), Polling(125))]
        );
        assert!(setting_changes(&current, &target, true).unwrap().is_empty());
        assert!(setting_changes(&current, &[Smart(true)], false).is_err());
    }

    #[test]
    fn stage_table_precedes_temporary_dpi_even_when_dpi_matches() {
        let dpi = Dpi { x: 700, y: 730 };
        let first = Setting::Stages(Stages {
            active: 0,
            values: vec![dpi],
        });
        let second = Setting::Stages(Stages {
            active: 0,
            values: vec![Dpi { x: 1600, y: 1600 }],
        });
        let temp = Setting::Dpi(dpi);
        let plan = setting_changes(
            &[first.clone(), temp.clone()],
            &[temp.clone(), second.clone()],
            false,
        )
        .unwrap();
        assert_eq!(plan, [(first, second), (temp.clone(), temp)]);
    }

    #[test]
    fn offline_edits_reject_stale_documents_and_hardware_commands() {
        let mut device = Device {
            mouse: None,
            state: Default::default(),
            lamps: Default::default(),
            switching: Default::default(),
        };
        assert!(
            device
                .edit(1, Edit::Automatic(Some(1)))
                .unwrap_err()
                .to_string()
                .contains("已更新")
        );
        assert!(
            device
                .edit(0, Edit::SelectSlot(1))
                .unwrap_err()
                .to_string()
                .contains("未连接")
        );
        assert!(device.edit(0, Edit::Automatic(Some(1))).is_err());
        assert_eq!(device.state.library.revision, 0);
    }
}
