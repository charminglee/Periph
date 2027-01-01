use device_core::profiles::Edit;

use super::profiles::{library_header, library_row};
use super::*;

struct ProgramTip(SharedString);

impl Render for ProgramTip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ThemeManager::current(cx);
        let m = &theme.metrics;
        gpui::base::Tooltip::new("program-tip")
            .max_w(px(440.))
            .bg(theme.colors.inverse_surface)
            .rounded(m.radius.sm)
            .px(m.spacing.md)
            .py(m.spacing.xs)
            .child(hint(self.0.clone(), cx).text_color(theme.colors.on_inverse))
    }
}

fn rule_label(entry: &str) -> (String, &'static str, IconName, String) {
    if let Some(pattern) = entry.strip_prefix("re:") {
        let file = pattern
            .trim_end_matches('$')
            .rsplit(r"\\")
            .next()
            .unwrap_or_default()
            .trim_start_matches('^')
            .replace(r"\.", ".")
            .replace(r"\-", "-");
        let title =
            if file.to_lowercase().ends_with(".exe") && !file.contains(['\\', '[', '(', '*', '?', '+', '|', '{']) {
                file
            } else {
                "正则匹配规则".into()
            };
        (title, "正则", IconName::Regex, pattern.trim().to_owned())
    } else {
        let path = entry.trim_matches('"').replace('/', "\\");
        if let Some((_, name)) = path.rsplit_once('\\') {
            (name.to_string(), "完整路径", IconName::AppWindow, path)
        } else {
            (path.clone(), "仅程序名", IconName::File, format!("任意目录下的 {path}"))
        }
    }
}

impl Periph {
    fn program_editor(&self, cx: &Context<Self>) -> Div {
        let error = self.programs.edit_error.as_ref();
        let input = TextInput::new(&self.programs.editor)
            .surface(Surface::Inverse)
            .invalid(error.is_some())
            .disabled(self.pending);
        let confirm = Button::new("confirm-program")
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Small)
            .icon_only(IconName::Check, "确认修改")
            .disabled(self.pending)
            .on_click(cx.listener(|ui, _, _, cx| ui.confirm_program(cx)));
        let cancel = Button::new("cancel-program")
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Small)
            .icon_only(IconName::X, "取消修改")
            .on_click(cx.listener(|ui, _, _, cx| {
                ui.programs.editing = None;
                cx.notify();
            }));
        library_row(true, cx)
            .p(px(10.))
            .capture_key_down(cx.listener(|ui, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    ui.programs.editing = None;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(
                column()
                    .min_w_0()
                    .flex_1()
                    .gap(px(6.))
                    .child(
                        row()
                            .gap(px(4.))
                            .child(
                                div()
                                    .debug_selector(|| "program-editor".into())
                                    .flex_1()
                                    .min_w_0()
                                    .child(input),
                            )
                            .child(confirm)
                            .child(cancel),
                    )
                    .when_some(error, |el, (_, error)| {
                        el.child(
                            hint(error.clone(), cx)
                                .debug_selector(|| "program-edit-error".into())
                                .text_color(ThemeManager::current(cx).colors.danger),
                        )
                    }),
            )
    }

    fn program_row(&self, index: usize, entry: &str, cx: &Context<Self>) -> Div {
        if self.programs.editing == Some(index) {
            return self.program_editor(cx);
        }
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let (name, label, icon, detail) = rule_label(entry);
        let expanded = self.programs.expanded == Some(index);
        let tip = SharedString::from(detail.clone());
        let info = gpui::base::Button::new(("program-detail", index))
            .debug_selector(|| format!("program-detail-{index}"))
            .accessibility_label(format!("{label}，{detail}"))
            .tooltip(move |_, cx| cx.new(|_| ProgramTip(tip.clone())).into())
            .cursor_pointer()
            .flex_1()
            .min_w_0()
            .flex_col()
            .items_start()
            .rounded(theme.metrics.radius.sm)
            .focus_visible(|s| s.shadow(theme.metrics.focus_ring(c.focus)))
            .child(
                row()
                    .w_full()
                    .min_w_0()
                    .gap(px(8.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_ellipsis_middle()
                            .font_weight(theme.typography.semibold)
                            .child(name),
                    )
                    .child(Badge::new(label).flex_shrink_0().line_height(px(16.))),
            )
            .child(
                hint(detail, cx)
                    .w_full()
                    .min_w_0()
                    .font_family(theme.typography.mono_family.clone())
                    .text_size(px(11.))
                    .text_left()
                    .when(!expanded, |el| el.truncate().text_ellipsis_middle())
                    .when(expanded, |el| el.whitespace_normal()),
            )
            .on_click(cx.listener(move |ui, _, _, cx| {
                ui.programs.expanded = (!expanded).then_some(index);
                cx.notify();
            }));
        let disabled = self.pending || self.programs.editing.is_some();
        let edit = Button::new(("edit-program", index))
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Small)
            .icon_only(IconName::Pencil, "编辑规则")
            .disabled(disabled)
            .on_click(cx.listener(move |ui, _, window, cx| {
                let programs = &mut ui.programs;
                programs.editing = Some(index);
                programs.edit_error = None;
                programs.expanded = None;
                programs.editor.update(cx, |input, cx| {
                    input.set_value(programs.rules[index].clone(), window, cx);
                    input.focus(window, cx);
                    input.select_all(window, cx);
                });
                cx.notify();
            }));
        let delete = Button::new(("remove-program", index))
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Small)
            .icon_only(IconName::Trash, "删除规则")
            .token_override(ButtonOverride {
                foreground: Some(c.danger),
                ..Default::default()
            })
            .disabled(disabled)
            .on_click(cx.listener(move |ui, _, _, cx| {
                ui.programs.rules.remove(index);
                ui.programs.expanded = None;
                ui.match_programs();
                cx.notify();
            }));
        library_row(false, cx)
            .debug_selector(|| format!("program-row-{index}"))
            .py(px(8.))
            .gap(px(8.))
            .child(IconSource::from(icon).render(theme.metrics.icon_size, c.text_muted))
            .child(info)
            .child(row().flex_shrink_0().child(edit).child(delete))
    }

    fn running_row(&self, index: usize, item: &Candidate, title: &str, cx: &Context<Self>) -> Div {
        let theme = ThemeManager::current(cx);
        let path = &item.program.path;
        let file = path.rsplit('\\').next().unwrap_or(path);
        let owner = item.owner.and_then(|id| self.state.library.profile(id).ok());
        let tip = match owner {
            Some(p) => format!("{title}\n{path}\n已关联「{}」", p.name),
            None => format!("{title}\n{path}"),
        };
        let tip = SharedString::from(tip);
        let info = column()
            .id(("running-info", index))
            .tooltip(move |_, cx| cx.new(|_| ProgramTip(tip.clone())).into())
            .min_w_0()
            .flex_1()
            .child(
                div()
                    .truncate()
                    .text_ellipsis_middle()
                    .font_weight(theme.typography.semibold)
                    .child(file.to_owned()),
            )
            .child(
                row()
                    .min_w_0()
                    .gap(px(6.))
                    .child(
                        hint(title.to_owned(), cx)
                            .min_w_0()
                            .truncate()
                            .text_color(theme.colors.on_inverse_muted),
                    )
                    .when(item.version_rule.is_some(), |el| {
                        el.child(Badge::new("版本目录").flex_shrink_0().line_height(px(14.)))
                    }),
            );
        let line = library_row(false, cx).py(px(8.)).px(px(10.)).gap(px(6.)).child(info);
        if let Some(p) = owner {
            if Some(p.id) == self.profile_id {
                return line.child(
                    hint("已关联", cx)
                        .debug_selector(|| format!("associated-{index}"))
                        .flex_shrink_0()
                        .text_color(theme.colors.success),
                );
            }
            return line.child(
                row()
                    .debug_selector(|| format!("associated-elsewhere-{index}"))
                    .max_w(relative(0.5))
                    .child(hint(p.name.clone(), cx).min_w_0().truncate())
                    .child(hint(" · 已关联", cx).flex_shrink_0()),
            );
        }
        let disabled = self.pending || self.programs.editing.is_some();
        let path = path.clone();
        line.when_some(item.version_rule.clone(), |el, rule| {
            el.child(
                div()
                    .id(("version-tip", index))
                    .tooltip(|_, cx| cx.new(|_| ProgramTip("用正则匹配不同版本的安装目录".into())).into())
                    .child(
                        Button::new(("add-version", index))
                            .size(ButtonSize::Compact)
                            .icon_only(IconName::Regex, "添加跨版本正则")
                            .disabled(disabled)
                            .on_click(
                                cx.listener(move |ui, _, window, cx| ui.add_programs(vec![rule.clone()], window, cx)),
                            ),
                    ),
            )
        })
        .child(
            action_button(("add-running", index), "添加")
                .size(ButtonSize::Compact)
                .icon(IconName::Plus)
                .disabled(disabled)
                .on_click(cx.listener(move |ui, _, window, cx| ui.add_programs(vec![path.clone()], window, cx))),
        )
    }

    fn running_programs(&self, cx: &Context<Self>) -> Div {
        let programs = &self.programs;
        let search = TextInput::new(&programs.search)
            .leading_icon(IconName::Search)
            .surface(Surface::Inverse);
        let refresh = Button::new("refresh-running")
            .icon_only(IconName::RotateCw, "刷新运行中窗口")
            .loading(programs.refreshing)
            .on_click(cx.listener(|ui, _, _, cx| ui.refresh_running(cx)));
        let query = programs.search.read(cx).value().trim().to_lowercase();
        let mut rows = programs
            .running
            .iter()
            .enumerate()
            .filter_map(|(index, item)| {
                let program = &item.program;
                let title = program
                    .titles
                    .iter()
                    .find(|t| t.to_lowercase().contains(&query))
                    .or_else(|| {
                        program
                            .titles
                            .first()
                            .filter(|_| program.path.to_lowercase().contains(&query))
                    })?;
                Some(self.running_row(index, item, title, cx))
            })
            .peekable();
        let list = if rows.peek().is_some() {
            column().gap(px(8.)).pr(px(6.)).children(rows)
        } else {
            let message = if let Some(error) = &programs.running_error {
                error.as_str()
            } else if programs.refreshing {
                "正在读取窗口…"
            } else if query.is_empty() {
                "暂无可添加的窗口"
            } else {
                "没有匹配的窗口"
            };
            column().child(EmptyState::new(message.to_owned()))
        };
        column()
            .gap(px(10.))
            .child(
                row()
                    .gap(px(8.))
                    .child(
                        div()
                            .debug_selector(|| "program-search".into())
                            .flex_1()
                            .min_w_0()
                            .child(search),
                    )
                    .child(refresh),
            )
            .child(ScrollArea::new("running-programs").h(px(248.)).child(list))
    }

    fn manual_program(&self, cx: &Context<Self>) -> Div {
        let programs = &self.programs;
        let disabled = self.pending || programs.editing.is_some();
        let modes = Segmented::new("program-mode", programs.regex)
            .label("匹配方式")
            .full_width(true)
            .options([("路径 / 程序名", false), ("正则表达式", true)])
            .on_change(cx.listener(|ui, &regex, window, cx| {
                ui.programs.regex = regex;
                ui.programs.manual_error = None;
                ui.programs.manual.update(cx, |input, cx| {
                    input.set_placeholder(if regex { REGEX_EXAMPLE } else { PATH_EXAMPLE }, window, cx);
                });
                cx.notify();
            }));
        let help = if let Some((_, error)) = &programs.manual_error {
            hint(error.clone(), cx)
                .debug_selector(|| "program-manual-error".into())
                .text_color(ThemeManager::current(cx).colors.danger)
        } else if programs.regex {
            hint("按完整路径匹配，默认忽略大小写。可省略 re: 前缀。", cx)
        } else {
            hint("只填文件名会匹配任意目录下的同名程序。", cx)
        };
        column()
            .gap(px(10.))
            .child(modes)
            .child(
                column()
                    .gap(px(6.))
                    .child(
                        div().debug_selector(|| "program-input".into()).child(
                            TextInput::new(&programs.manual)
                                .surface(Surface::Inverse)
                                .invalid(programs.manual_error.is_some())
                                .disabled(disabled),
                        ),
                    )
                    .child(help),
            )
            .child(
                row().justify_end().child(
                    primary_button("add-manual", "添加")
                        .disabled(disabled)
                        .on_click(cx.listener(|ui, _, window, cx| ui.add_manual_program(window, cx))),
                ),
            )
    }

    pub(in crate::desktop) fn program_card(&self, compact: bool, cx: &Context<Self>) -> Card {
        let theme = ThemeManager::current(cx);
        let programs = &self.programs;
        let header = library_header(
            "前台程序关联",
            "前台程序关联说明",
            concat!(
                "前台程序变化时自动切换到关联配置，未匹配时保持当前配置。同一规则只能关联一个配置。\n",
                "优先匹配完整路径，其次是 re: 正则表达式，最后是程序名。多条正则匹配时优先使用靠前的配置。\n",
                "点击规则可展开完整内容。删除全部规则并保存即可解除关联。"
            ),
            cx,
        );
        let Some(profile) = self.profile_id.and_then(|id| self.state.library.profile(id).ok()) else {
            return card().child(header).child(EmptyState::new("请先新建本地配置"));
        };
        let count = programs.rules.len();
        let header = header
            .child(Badge::new(format!("{count} / {MAX_PROGRAMS}")).font_family(theme.typography.mono_family.clone()));
        let list = column().gap(px(8.)).pr(px(6.)).children(
            programs
                .rules
                .iter()
                .enumerate()
                .map(|(i, entry)| self.program_row(i, entry, cx)),
        );
        let rules = column()
            .debug_selector(|| "program-rules".into())
            .min_w_0()
            .when(!compact, |el| el.flex_1())
            .when(count == 0, |el| {
                el.justify_center().child(EmptyState::new("暂无关联程序"))
            })
            .when(count > 0, |el| {
                el.child(
                    ScrollArea::new("program-list")
                        .track_scroll(&programs.scroll)
                        .h_auto()
                        .max_h(px(328.))
                        .child(list),
                )
            });
        let source = Segmented::new("program-source", programs.source)
            .full_width(true)
            .label("添加程序")
            .options([
                ("运行中", Source::Running),
                ("浏览文件", Source::Browse),
                ("手动 / 正则", Source::Manual),
            ])
            .on_change(cx.listener(|ui, &source, _, cx| {
                ui.programs.source = source;
                if source == Source::Running {
                    ui.refresh_running(cx);
                }
                cx.notify();
            }));
        let panel = column()
            .min_w_0()
            .gap(px(10.))
            .border_color(theme.colors.rule)
            .when(compact, |el| el.border_t_1().pt(CARD_GAP))
            .when(!compact, |el| {
                el.w(relative(0.44)).min_w(px(300.)).border_l_1().pl(CARD_GAP)
            })
            .child(source)
            .child(match programs.source {
                Source::Running => self.running_programs(cx),
                Source::Manual => self.manual_program(cx),
                Source::Browse => column().flex_grow_1().justify_center().child(
                    EmptyState::new("选择可执行文件")
                        .description("可多选 .exe 文件，按完整路径添加。")
                        .action(
                            primary_button("browse-programs", "浏览")
                                .icon(IconName::FolderOpen)
                                .disabled(self.pending || programs.editing.is_some() || programs.picking)
                                .on_click(cx.listener(|ui, _, window, cx| ui.browse_programs(window, cx))),
                        ),
                ),
            });
        let dirty = programs.rules != profile.programs;
        let actions = row()
            .justify_end()
            .gap(px(8.))
            .child(
                action_button("revert-programs", "取消")
                    .disabled(self.pending || !programs.has_draft(profile, cx))
                    .on_click(cx.listener(|ui, _, window, cx| ui.load_profile(ui.profile_id, window, cx))),
            )
            .child(
                primary_button("save-programs", "保存")
                    .disabled(self.pending || !dirty || programs.editing.is_some())
                    .on_click(cx.listener(|ui, _, _, cx| {
                        if let Some(id) = ui.profile_id {
                            ui.edit(
                                Edit::Programs {
                                    id,
                                    programs: ui.programs.rules.clone(),
                                },
                                cx,
                            );
                        }
                    })),
            );
        card()
            .child(header)
            .child(
                column()
                    .gap(CARD_GAP)
                    .when(!compact, |el| el.flex_row())
                    .child(rules)
                    .child(panel),
            )
            .child(actions)
    }
}
