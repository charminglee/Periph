use device_core::profiles::Edit;

use super::*;

impl Center {
    pub(super) fn edit(&mut self, edit: Edit, cx: &mut Context<Self>) {
        self.submit(
            Command::Edit {
                revision: self.state.library.revision,
                edit,
            },
            cx,
        )
    }

    pub(super) fn load_profile(&mut self, id: Option<u32>, window: &mut Window, cx: &mut Context<Self>) {
        self.profile_id = id;
        let p = id.and_then(|id| self.state.library.profile(id).ok());
        self.profile_name.update(cx, |s, cx| {
            s.set_value(p.map(|p| p.name.clone()).unwrap_or_default(), window, cx)
        });
        self.programs.update(cx, |s, cx| {
            s.set_value(p.map(|p| p.programs.join("\n")).unwrap_or_default(), window, cx)
        });
        cx.notify();
    }

    pub(super) fn confirm_edit(
        &self,
        title: &'static str,
        prompt: impl Into<SharedString>,
        edit: Edit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let revision = self.state.library.revision;
        let accept = cx.listener(move |ui, _, _, cx| {
            if ui.state.library.revision == revision && !ui.pending {
                ui.edit(edit.clone(), cx);
            }
        });
        nyui::overlay::confirm("library-edit", title, prompt, window, cx, accept);
    }

    pub(super) fn profile_actions(&self, cx: &mut Context<Self>) -> Div {
        let disabled = self.pending || self.state.connection != Connection::Online;
        row()
            .gap(px(8.))
            .child(
                action_button("overwrite", "用当前设置覆盖")
                    .disabled(disabled || self.profile_id.is_none())
                    .on_click(cx.listener(|ui, _, window, cx| {
                        if let Some(id) = ui.profile_id
                            && let Ok(p) = ui.state.library.profile(id)
                        {
                            ui.confirm_edit(
                                "覆盖本地配置",
                                format!("用鼠标的当前设置覆盖「{}」？程序关联会保留。", p.name),
                                Edit::Capture {
                                    id:   Some(id),
                                    name: p.name.clone(),
                                },
                                window,
                                cx,
                            );
                        }
                    })),
            )
            .child(
                primary_button("capture", "以当前设置新建")
                    .disabled(disabled)
                    .on_click(cx.listener(|ui, _, _, cx| {
                        let mut name = ui.profile_name.read(cx).value().trim().to_string();
                        let profiles = &ui.state.library.profiles;
                        if name.is_empty() || profiles.iter().any(|p| p.name == name) {
                            let mut n = profiles.len() + 1;
                            name = format!("配置 {n}");
                            while profiles.iter().any(|p| p.name == name) {
                                n += 1;
                                name = format!("配置 {n}");
                            }
                        }
                        ui.edit(Edit::Capture { id: None, name }, cx)
                    })),
            )
    }

    fn local_profiles(&self, cx: &mut Context<Self>) -> Section {
        let theme = ThemeManager::current(cx);
        let library = &self.state.library;
        let online = self.state.connection == Connection::Online;
        let manual = library
            .manual
            .filter(|&id| Some(id) != self.state.current_profile)
            .and_then(|id| library.profile(id).ok());
        let mut list = column().gap(px(8.));
        for p in &library.profiles {
            let id = p.id;
            let active = self.state.current_profile == Some(id);
            let item = gpui::base::Button::new(("profile", id as usize))
                .accessibility_label(p.name.clone())
                .focus_visible(|style| style.shadow(theme.metrics.focus_ring(theme.colors.focus)))
                .flex_1()
                .min_w_0()
                .h(px(32.))
                .cursor_pointer()
                .disabled(self.pending)
                .child(
                    div()
                        .w_full()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(p.name.clone()),
                )
                .on_click(cx.listener(move |ui, _, w, cx| ui.load_profile(Some(id), w, cx)));
            let activate = if active {
                primary_button(("activate", id as usize), "生效中")
            } else {
                action_button(("activate", id as usize), "切换")
            }
            .disabled(self.pending || !online)
            .on_click(cx.listener(move |ui, _, _, cx| ui.edit(Edit::Activate(id), cx)));
            list = list.child(library_row(self.profile_id == Some(id), cx).child(item).child(activate));
        }
        let mut local = section("本地配置").flex_1().when_some(manual, |section, p| {
            section.action(hint(format!("手动 · {}", p.name), cx).max_w(px(135.)).truncate())
        });
        if !library.profiles.is_empty() {
            local = local.child(list);
        }
        let name = TextInput::new(&self.profile_name)
            .surface(Surface::Inverse)
            .disabled(self.pending);
        if let Some(id) = self.profile_id {
            local = local.child(
                row()
                    .gap(px(6.))
                    .flex_wrap()
                    .child(div().flex_1().min_w(px(90.)).child(name))
                    .child(
                        action_button("rename", "改名")
                            .size(ButtonSize::Compact)
                            .disabled(self.pending)
                            .on_click(cx.listener(move |ui, _, _, cx| {
                                let name = ui.profile_name.read(cx).value().trim().to_string();
                                ui.edit(Edit::Rename { id, name }, cx)
                            })),
                    )
                    .child(
                        action_button("copy", "复制")
                            .size(ButtonSize::Compact)
                            .disabled(self.pending)
                            .on_click(cx.listener(move |ui, _, _, cx| {
                                let mut name = ui.profile_name.read(cx).value().trim().to_string();
                                if ui.state.library.profile(id).is_ok_and(|p| p.name == name) {
                                    name.push_str(" 副本")
                                }
                                ui.edit(Edit::Duplicate { id, name }, cx)
                            })),
                    )
                    .child(
                        action_button("remove", "删除")
                            .size(ButtonSize::Compact)
                            .disabled(self.pending)
                            .on_click(cx.listener(move |ui, _, window, cx| {
                                if let Ok(p) = ui.state.library.profile(id) {
                                    ui.confirm_edit(
                                        "删除本地配置",
                                        format!("删除「{}」和它的程序关联？", p.name),
                                        Edit::Delete(id),
                                        window,
                                        cx,
                                    );
                                }
                            })),
                    )
                    .child(library_help(
                        "本地配置说明",
                        "切换会写入当前槽。复制时不带程序关联。",
                        cx,
                    )),
            );
        } else {
            local = local
                .child(name)
                .child(hint("连接鼠标后，点击「以当前设置新建」保存本地副本。", cx));
        }
        local
    }

    fn onboard_profiles(&self, cx: &mut Context<Self>) -> Section {
        let theme = ThemeManager::current(cx);
        let board = &self.state.board;
        let mut card = section("鼠标板载配置").flex_1();
        if self.state.connection != Connection::Online {
            return card.child(EmptyState::new("鼠标未连接").description("连接后可以查看和写入板载槽位。"));
        }
        let write_menu = SelectMenu::single(
            "write-target",
            None,
            cx.listener(|ui, choice: &Option<(u8, bool)>, window, cx| {
                let Some((slot, create)) = *choice else { return };
                let Some(id) = ui.profile_id else { return };
                let Ok(p) = ui.state.library.profile(id) else { return };
                if create {
                    ui.confirm_edit(
                        "新建板载槽位",
                        format!("将「{}」保存到空闲的板载槽位 {slot}？", p.name),
                        Edit::CreateSlot { id, slot },
                        window,
                        cx,
                    );
                } else {
                    ui.confirm_edit(
                        "写入板载配置",
                        format!(
                            "把「{}」写入鼠标槽位 {slot}？将替换该槽的按键、宏、DPI 档位和亮度。",
                            p.name
                        ),
                        Edit::StoreSlot { id, slot },
                        window,
                        cx,
                    );
                }
            }),
        );
        let mut menu = write_menu.title("选择写入槽位");
        let mut list = column().gap(px(8.));
        let mut free = (3..=6).filter(|slot| board.error.is_none() && !board.slots.contains(slot));
        for slot in board.slots.iter().copied().chain(free.clone()) {
            let active = Some(slot) == board.active;
            let empty = !board.slots.contains(&slot);
            let name = if empty {
                "空槽位".to_owned()
            } else {
                board
                    .slot_names
                    .get(&slot)
                    .cloned()
                    .unwrap_or_else(|| format!("配置 {slot}"))
            };
            let label = format!("槽 {slot} · {name}");
            if !empty {
                menu = menu.option(("save-slot", slot as usize), label.clone(), Some((slot, false)));
            }
            let select = gpui::base::Button::new(("slot", slot as usize))
                .flex_1()
                .min_w_0()
                .h(px(19.5))
                .accessibility_label(label)
                .focus_visible(|style| style.shadow(theme.metrics.focus_ring(theme.colors.focus)))
                .disabled(self.pending || active || empty)
                .when(!active && !self.pending && !empty, |el| el.cursor_pointer())
                .child(
                    row()
                        .w_full()
                        .gap(px(10.))
                        .line_height(px(19.5))
                        .child(
                            hint(format!("槽 {slot}"), cx)
                                .flex_shrink_0()
                                .text_size(px(11.))
                                .text_color(theme.colors.on_inverse_muted)
                                .font_family(theme.typography.mono_family.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(name),
                        ),
                )
                .on_click(cx.listener(move |ui, _, _, cx| ui.edit(Edit::SelectSlot(slot), cx)));
            let mut line = library_row(active, cx).when(empty, |s| s.opacity(0.5)).child(select);
            if board.managed_slots.contains(&slot) && !active {
                line = line.child(
                    library_delete(("remove-slot", slot as usize), self.pending, cx).on_click(cx.listener(
                        move |ui, _, window, cx| {
                            ui.confirm_edit(
                                "删除板载槽位",
                                format!("删除外设中心创建的板载槽位 {slot}？本地配置会保留。"),
                                Edit::RemoveSlot(slot),
                                window,
                                cx,
                            );
                        },
                    )),
                );
            }
            list = list.child(line);
        }
        let free = free.next();
        if let Some(slot) = free {
            menu = menu.option("new-slot", format!("槽 {slot} · 保存到空槽"), Some((slot, true)));
        }
        let write = action_button("write-slot", "写入").size(ButtonSize::Small).disabled(
            self.pending
                || self.profile_id.is_none()
                || board.error.is_some()
                || (board.slots.is_empty() && free.is_none()),
        );
        card = card
            .action(
                row()
                    .gap(px(6.))
                    .child(library_help(
                        "板载配置说明",
                        "点击槽位即可切换。写入时使用左侧选中的本地配置。",
                        cx,
                    ))
                    .child(
                        Select::new(write, "选择写入槽位")
                            .trigger_with(|button, open, _, _| button.toggled(open))
                            .menu(menu),
                    ),
            )
            .child(list);
        if let Some(err) = &board.error {
            card = card.child(hint(err.clone(), cx));
        }
        card
    }

    pub(super) fn profiles(&self, cx: &mut Context<Self>) -> Div {
        let library = &self.state.library;
        let active = self.state.board.active;
        let status = library.automatic_slot.map(|slot| {
            if Some(slot) != active {
                format!("已暂停，切回槽位 {slot} 后恢复")
            } else {
                format!("仅在槽位 {slot} 生效")
            }
        });
        let help = library_help(
            "前台程序关联说明",
            concat!(
                "开启后仅更改当前槽，未匹配时保持当前配置。\n",
                "每行填写文件名、完整路径或以 re: 开头的正则表达式。留空保存可解除关联。\n",
                r"正则示例  re:\\Games\\v\d+\\game\.exe$"
            ),
            cx,
        );
        let switch = switch(
            "auto-profile",
            "按前台程序切换",
            library.automatic_slot.is_some(),
            self.pending || library.manual.is_none() || (active.is_none() && library.automatic_slot.is_none()),
            cx.listener(move |ui, on: &bool, _, cx| ui.edit(Edit::Automatic(if *on { active } else { None }), cx)),
        );
        let mut automatic = section("前台程序关联").action(
            row()
                .gap(px(10.))
                .when_some(status, |row, status| row.child(hint(status, cx)))
                .child(help)
                .child(switch),
        );
        if let Some(p) = self.profile_id.and_then(|id| library.profile(id).ok()) {
            let id = p.id;
            automatic = automatic
                .child(library_editor(&self.programs, "关联程序", self.pending, cx))
                .child(
                    row()
                        .gap(px(10.))
                        .child(hint(format!("关联到「{}」", p.name), cx).flex_1().min_w_0().truncate())
                        .child(
                            primary_button("save-programs", "保存关联")
                                .disabled(self.pending)
                                .on_click(cx.listener(move |ui, _, _, cx| {
                                    match parse_programs(&ui.programs.read(cx).value()) {
                                        Ok(programs) => ui.edit(Edit::Programs { id, programs }, cx),
                                        Err(e) => {
                                            ui.message = Err(e.to_string());
                                            cx.notify();
                                        },
                                    }
                                })),
                        ),
                );
        }
        column()
            .gap(px(14.))
            .child(
                row()
                    .items_stretch()
                    .gap(px(14.))
                    .child(self.local_profiles(cx))
                    .child(self.onboard_profiles(cx)),
            )
            .child(automatic)
    }
}

pub(super) fn library_row(active: bool, cx: &App) -> Div {
    let theme = ThemeManager::current(cx);
    let c = theme.colors;
    row()
        .px(px(12.))
        .py(px(11.))
        .gap(px(12.))
        .line_height(px(20.))
        .rounded(theme.metrics.radius.sm)
        .border(theme.metrics.border)
        .border_color(if active { c.input_border } else { c.rule })
        .bg(if active { c.surface_muted } else { rgb(0x151518).into() })
        .hover(move |style| style.bg(c.surface_hover))
}

pub(super) fn library_delete(id: impl Into<ElementId>, disabled: bool, cx: &App) -> gpui::base::Button {
    let theme = ThemeManager::current(cx);
    let c = theme.colors;
    let id = id.into();
    gpui::base::Button::new(id.clone())
        .debug_selector(|| id.to_string())
        .accessibility_label("删除")
        .disabled(disabled)
        .h(px(20.))
        .px(px(6.))
        .rounded(theme.metrics.radius.sm)
        .text_size(px(12.))
        .line_height(px(18.))
        .text_color(c.text_muted)
        .when(disabled, |el| el.opacity(theme.elevation.disabled_opacity))
        .when(!disabled, |el| el.cursor_pointer())
        .focus_visible(|s| s.shadow(theme.metrics.focus_ring(c.focus)))
        .hover(|s| s.bg(c.surface_hover).text_color(c.danger))
        .child("删除")
}

pub(super) fn library_help(label: &'static str, text: &'static str, cx: &App) -> gpui::base::Popover {
    let theme = ThemeManager::current(cx);
    let c = theme.colors;
    gpui::base::Popover::new(label)
        .offset(px(4.))
        .trigger(
            gpui::base::Button::new("help")
                .debug_selector(|| label.to_owned())
                .accessibility_label(label)
                .size(px(20.))
                .cursor_pointer()
                .rounded(theme.metrics.radius.sm)
                .hover(|s| s.bg(c.surface_hover))
                .focus_visible(|s| s.shadow(theme.metrics.focus_ring(c.focus)))
                .child(IconSource::from(IconName::Info).render(px(14.), c.text_muted)),
        )
        .content(move |_, _, cx| {
            popup_menu_surface(&theme, px(0.), 1., false, hint(text, cx))
                .w(px(320.))
                .p(px(12.))
        })
}
