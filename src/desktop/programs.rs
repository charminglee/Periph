mod view;

use device_core::profiles::{Edit, MAX_PROGRAMS, program_key, versioned_program};
use nyui::windows_shell::tray::window_hwnd;
use periph::platform::programs::{FileKind, RunningProgram, pick, running};

use super::*;

const PATH_EXAMPLE: &str = r"game.exe 或 C:\Apps\tool.exe";
const REGEX_EXAMPLE: &str = r"^C:\\Games\\v\d+\\game\.exe$";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Running,
    Browse,
    Manual,
}

struct Candidate {
    program:      RunningProgram,
    version_rule: Option<String>,
    owner:        Option<u32>,
}

pub(super) enum Change {
    Manual,
    Add,
    Edit,
    Remove,
}

pub(super) struct Programs {
    pub(super) saving: Option<Change>,
    scroll:            ScrollHandle,
    expanded:          Option<usize>,
    editing:           Option<usize>,
    editor:            Entity<InputState>,
    edit_error:        Option<(SharedString, String)>,
    source:            Source,
    manual:            Entity<InputState>,
    regex:             bool,
    manual_error:      Option<(SharedString, String)>,
    search:            Entity<InputState>,
    running:           Vec<Candidate>,
    refreshing:        bool,
    running_error:     Option<String>,
    picking:           bool,
}

impl Programs {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Periph>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("筛选窗口、程序名或路径"));
        let manual = cx.new(|cx| InputState::new(window, cx).placeholder(PATH_EXAMPLE));
        let editor = cx.new(|cx| InputState::new(window, cx).placeholder("文件名、完整路径或 re: 正则"));
        cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        for input in [&manual, &editor] {
            cx.subscribe_in(input, window, |ui, input, event: &InputEvent, window, cx| {
                let editing = *input == ui.programs.editor;
                match event {
                    InputEvent::PressEnter { .. } if editing => ui.confirm_program(window, cx),
                    InputEvent::PressEnter { .. } => ui.add_manual_program(window, cx),
                    InputEvent::Change => {
                        let error = if editing {
                            &mut ui.programs.edit_error
                        } else {
                            &mut ui.programs.manual_error
                        };
                        // 回车也会触发 Change，只有实际修改过内容才清除校验提示。
                        if error
                            .as_ref()
                            .is_some_and(|(value, _)| *value != input.read(cx).value())
                        {
                            *error = None;
                        }
                        cx.notify();
                    },
                    _ => {},
                }
            })
            .detach();
        }
        Self {
            saving: None,
            scroll: ScrollHandle::new(),
            expanded: None,
            editing: None,
            editor,
            edit_error: None,
            source: Source::Running,
            manual,
            regex: false,
            manual_error: None,
            search,
            running: Vec::new(),
            refreshing: false,
            running_error: None,
            picking: false,
        }
    }

    pub(super) fn reset_rule_selection(&mut self) {
        self.expanded = None;
        self.editing = None;
        self.edit_error = None;
    }

    pub(super) fn has_draft(&self, cx: &App) -> bool {
        self.editing.is_some() || self.picking || !self.manual.read(cx).value().trim().is_empty()
    }
}

impl Periph {
    pub(super) fn select_profile(&mut self, id: u32, window: &mut Window, cx: &mut Context<Self>) {
        if self.profile_id == Some(id) {
            return;
        }
        if let Some(profile) = self.profile_id.and_then(|id| self.state.library.profile(id).ok())
            && self.programs.has_draft(cx)
        {
            let discard = cx.listener(move |ui, _, window, cx| ui.load_profile(Some(id), window, cx));
            nyui::overlay::confirm(
                "discard-programs",
                "放弃正在编辑的规则？",
                format!("切换配置会丢弃「{}」中尚未确认的输入。", profile.name),
                window,
                cx,
                discard,
            );
        } else {
            self.load_profile(Some(id), window, cx);
        }
    }

    pub(super) fn load_profile(&mut self, id: Option<u32>, window: &mut Window, cx: &mut Context<Self>) {
        self.profile_id = id;
        let programs = &mut self.programs;
        programs.reset_rule_selection();
        programs.manual_error = None;
        programs.manual.update(cx, |input, cx| input.set_value("", window, cx));
        programs.scroll.set_offset(Point::default());
        self.match_programs();
        cx.notify();
    }

    pub(super) fn match_programs(&mut self) {
        for candidate in &mut self.programs.running {
            candidate.owner = self.state.library.for_program(&candidate.program.path);
        }
    }

    fn program_rules(&self) -> &[String] {
        self.profile_id
            .and_then(|id| self.state.library.profile(id).ok())
            .map_or(&[], |p| p.programs.as_slice())
    }

    fn save_programs(&mut self, programs: Vec<String>, change: Change, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.profile_id else { return };
        if self.pending || self.programs.saving.is_some() {
            return;
        }
        self.edit(Edit::Programs { id, programs }, cx);
        if self.pending {
            self.programs.saving = Some(change);
        } else {
            nyui::show_toast(window, cx, || {
                Toast::new("program-error", ToastKind::Error, "未能提交程序关联，请重试")
            });
        }
    }

    pub(super) fn finish_programs(&mut self, success: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(change) = self.programs.saving.take() else {
            return;
        };
        if !success {
            self.closing = false;
            return;
        }
        match change {
            Change::Manual => {
                self.programs
                    .manual
                    .update(cx, |input, cx| input.set_value("", window, cx));
                self.programs.scroll.scroll_to_bottom();
            },
            Change::Add => self.programs.scroll.scroll_to_bottom(),
            Change::Edit => self.programs.editing = None,
            Change::Remove => self.programs.expanded = None,
        }
        self.finish_close(window);
    }

    pub(super) fn refresh_running(&mut self, cx: &mut Context<Self>) {
        if self.device != Device::Mouse || self.page != 6 {
            self.programs.running.clear();
            return;
        }
        if self.programs.refreshing || self.programs.source != Source::Running || cfg!(test) {
            return;
        }
        self.programs.refreshing = true;
        self.programs.running_error = None;
        let task = cx.background_spawn(async { running() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |ui, cx| {
                ui.programs.refreshing = false;
                if ui.device != Device::Mouse || ui.page != 6 {
                    return;
                }
                match result {
                    Ok(programs) => {
                        ui.programs.running = programs
                            .into_iter()
                            .map(|program| Candidate {
                                version_rule: versioned_program(&program.path),
                                program,
                                owner: None,
                            })
                            .collect();
                        ui.match_programs();
                    },
                    Err(error) => {
                        ui.programs.running.clear();
                        ui.programs.running_error = Some(error.to_string());
                    },
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn validate_program(&self, rules: &[String], raw: &str, editing: Option<usize>) -> Result<String, String> {
        let raw = raw.trim();
        let entry = if let Some(pattern) = raw.strip_prefix("re:") {
            format!("re:{}", pattern.trim())
        } else {
            raw.trim_matches('"').replace('/', "\\")
        };
        let key = program_key(&entry).map_err(|e| e.to_string())?;
        let duplicate = |rule: &String| match rule.strip_prefix("re:") {
            Some(pattern) => key.strip_prefix("re:") == Some(pattern.trim()),
            None => program_key(rule).is_ok_and(|k| k == key),
        };
        if rules
            .iter()
            .enumerate()
            .any(|(i, rule)| Some(i) != editing && duplicate(rule))
        {
            return Err("此规则已在当前列表中".into());
        }
        if let Some(profile) = self
            .state
            .library
            .profiles
            .iter()
            .find(|p| Some(p.id) != self.profile_id && p.programs.iter().any(duplicate))
        {
            return Err(format!("已被配置「{}」占用", profile.name));
        }
        if editing.is_none() && rules.len() >= MAX_PROGRAMS {
            return Err(format!("每个配置最多关联 {MAX_PROGRAMS} 个程序"));
        }
        Ok(entry)
    }

    fn confirm_program(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.programs.editing else { return };
        if self.pending {
            return;
        }
        let value = self.programs.editor.read(cx).value();
        let rules = self.program_rules();
        let Some(original) = rules.get(index) else { return };
        match self.validate_program(rules, &value, Some(index)) {
            Ok(entry) if *original == entry => self.programs.editing = None,
            Ok(entry) => {
                let mut next = rules.to_vec();
                next[index] = entry;
                self.save_programs(next, Change::Edit, window, cx);
            },
            Err(error) => self.programs.edit_error = Some((value, error)),
        }
        cx.notify();
    }

    fn add_manual_program(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending || self.programs.editing.is_some() {
            return;
        }
        let value = self.programs.manual.read(cx).value();
        let mut raw = value.trim().to_owned();
        if self.programs.regex && !raw.starts_with("re:") {
            raw.insert_str(0, "re:");
        }
        let rules = self.program_rules();
        match self.validate_program(rules, &raw, None) {
            Ok(entry) => {
                let mut next = rules.to_vec();
                next.push(entry);
                self.programs.manual_error = None;
                self.save_programs(next, Change::Manual, window, cx);
            },
            Err(error) => self.programs.manual_error = Some((value, error)),
        }
        cx.notify();
    }

    fn add_programs(&mut self, paths: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending || self.programs.editing.is_some() {
            return;
        }
        let mut next = self.program_rules().to_vec();
        let before = next.len();
        let total = paths.len();
        let mut first_error = None;
        for path in paths {
            if next.len() == MAX_PROGRAMS {
                first_error.get_or_insert_with(|| format!("每个配置最多关联 {MAX_PROGRAMS} 个程序"));
                break;
            }
            match self.validate_program(&next, &path, None) {
                Ok(entry) => next.push(entry),
                Err(error) => {
                    first_error.get_or_insert(error);
                },
            }
        }
        let added = next.len() - before;
        if added > 0 {
            self.save_programs(next, Change::Add, window, cx);
        }
        if let Some(error) = first_error {
            let message = if total == 1 {
                error
            } else {
                format!("跳过 {} 项。{error}", total - added)
            };
            nyui::show_toast(window, cx, move || {
                Toast::new("program-error", ToastKind::Error, message.clone())
            });
        }
        cx.notify();
    }

    fn browse_programs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(owner) = window_hwnd(window) else { return };
        let profile = self.profile_id;
        self.programs.picking = true;
        let (sender, receiver) = async_channel::bounded(1);
        std::thread::spawn(move || {
            let _ = sender.send_blocking(pick(owner, FileKind::Programs));
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = receiver.recv().await;
            let _ = this.update_in(cx, |ui, window, cx| {
                ui.programs.picking = false;
                if profile == ui.profile_id && ui.connected {
                    match result {
                        Ok(Ok(paths)) => ui.add_programs(paths, window, cx),
                        _ => nyui::show_toast(window, cx, || {
                            Toast::new("pick-error", ToastKind::Error, "无法选择程序文件")
                        }),
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

#[cfg(test)]
#[path = "../tests/desktop/programs.rs"]
mod tests;
