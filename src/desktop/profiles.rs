use super::*;
use device_core::profiles::Edit;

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

    pub(super) fn load_profile(
        &mut self,
        id: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.profile_id = id;
        let p = id.and_then(|id| self.state.library.profile(id).ok());
        self.profile_name.update(cx, |s, cx| {
            s.set_value(p.map(|p| p.name.clone()).unwrap_or_default(), window, cx)
        });
        self.programs.update(cx, |s, cx| {
            s.set_value(
                p.map(|p| p.programs.join("\n")).unwrap_or_default(),
                window,
                cx,
            )
        });
        cx.notify();
    }

    pub(super) fn profiles(&self, cx: &mut Context<Self>) -> Div {
        let library = &self.state.library;
        let online = self.state.connection == Connection::Online;
        let busy = self.pending;
        let selected = self.profile_id.and_then(|id| library.profile(id).ok());
        let manual = library
            .manual
            .and_then(|id| library.profile(id).ok())
            .map_or("未选择", |p| p.name.as_str());
        let mut list = row().gap_2().flex_wrap();
        for p in &library.profiles {
            let id = p.id;
            let name = if self.state.current_profile == Some(id) {
                format!("{} · 使用中", p.name)
            } else {
                p.name.clone()
            };
            list = list.child(
                option(("profile", id as usize), name, Some(id) == self.profile_id)
                    .disabled(busy)
                    .on_click(cx.listener(move |ui, _, w, cx| ui.load_profile(Some(id), w, cx))),
            );
        }
        let mut local = group()
            .child(
                row()
                    .justify_between()
                    .child(title("本地配置"))
                    .child(hint(format!("手动配置 · {manual}"))),
            )
            .when(selected.is_some(), |g| g.child(list))
            .child(
                row()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.profile_name)))
                    .child(
                        Button::new("capture")
                            .label("以当前设置新建")
                            .disabled(busy || !online)
                            .on_click(cx.listener(|ui, _, _, cx| {
                                let name = ui.profile_name.read(cx).value().trim().to_string();
                                ui.edit(Edit::Capture { id: None, name }, cx)
                            })),
                    ),
            );
        if let Some(p) = selected {
            let id = p.id;
            local = local
                .child(
                    row()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            Button::new("activate")
                                .primary()
                                .label("切换")
                                .disabled(busy || !online)
                                .on_click(
                                    cx.listener(move |ui, _, _, cx| {
                                        ui.edit(Edit::Activate(id), cx)
                                    }),
                                ),
                        )
                        .child(
                            Button::new("overwrite")
                                .label("用当前设置覆盖")
                                .disabled(busy || !online)
                                .on_click(cx.listener(move |ui, _, _, cx| {
                                    if let Ok(p) = ui.state.library.profile(id) {
                                        ui.confirm = Some((
                                            format!(
                                                "用鼠标当前的设置覆盖「{}」？原有程序关联保留。",
                                                p.name
                                            ),
                                            Edit::Capture {
                                                id: Some(id),
                                                name: p.name.clone(),
                                            },
                                        ));
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(Button::new("rename").label("改名").disabled(busy).on_click(
                            cx.listener(move |ui, _, _, cx| {
                                let name = ui.profile_name.read(cx).value().trim().to_string();
                                ui.edit(Edit::Rename { id, name }, cx)
                            }),
                        ))
                        .child(Button::new("copy").label("复制").disabled(busy).on_click(
                            cx.listener(move |ui, _, _, cx| {
                                let mut name = ui.profile_name.read(cx).value().trim().to_string();
                                if ui.state.library.profile(id).is_ok_and(|p| p.name == name) {
                                    name.push_str(" 副本")
                                }
                                ui.edit(Edit::Duplicate { id, name }, cx)
                            }),
                        ))
                        .child(Button::new("remove").label("删除").disabled(busy).on_click(
                            cx.listener(move |ui, _, _, cx| {
                                if let Ok(p) = ui.state.library.profile(id) {
                                    ui.confirm = Some((
                                        format!("删除本地配置「{}」和它的程序关联？", p.name),
                                        Edit::Delete(id),
                                    ));
                                    cx.notify();
                                }
                            }),
                        )),
                )
                .child(hint(
                    "切换会写入当前槽。修改后需点击覆盖保存，复制时不带程序关联。",
                ));
        } else {
            local = local.child(hint("连接鼠标后输入名称，新建一份当前设置的本地副本。"));
        }
        let active = self.state.board.active;
        let status = match library.automatic_slot {
            Some(slot) if Some(slot) != active => format!("已暂停，切回槽位 {slot} 后恢复"),
            Some(slot) => format!("仅在槽位 {slot} 生效，离开关联程序后恢复手动配置"),
            None => "开启后仅更改当前槽，离开关联程序后恢复手动配置".into(),
        };
        let mut automatic = group().child(pair(
            "按前台程序切换",
            status,
            Switch::new("auto-profile")
                .checked(library.automatic_slot.is_some())
                .disabled(
                    busy || library.manual.is_none()
                        || (active.is_none() && library.automatic_slot.is_none()),
                )
                .on_click(cx.listener(move |ui, on: &bool, _, cx| {
                    ui.edit(Edit::Automatic(if *on { active } else { None }), cx)
                })),
        ));
        if let Some(p) = selected {
            let id = p.id;
            automatic = automatic
                .child(hint(format!(
                    "关联到「{}」 · 每行填写文件名、完整路径或以 re: 开头的正则表达式",
                    p.name
                )))
                .child(Textarea::new(&self.programs).h(px(72.)))
                .child(
                    row()
                        .gap_2()
                        .child(
                            Button::new("save-programs")
                                .label("保存关联")
                                .disabled(busy)
                                .on_click(cx.listener(move |ui, _, _, cx| {
                                    match parse_programs(&ui.programs.read(cx).value()) {
                                        Ok(programs) => {
                                            ui.edit(Edit::Programs { id, programs }, cx)
                                        }
                                        Err(e) => {
                                            ui.message = Err(e.to_string());
                                            cx.notify();
                                        }
                                    }
                                })),
                        )
                        .child(hint(
                            r"正则示例  re:\\Games\\v\d+\\game\.exe$  ·  留空保存可解除关联",
                        )),
                );
        }
        let mut page = column().gap_4().child(local).child(automatic);
        if online {
            let board = &self.state.board;
            let mut slots = group().child(title("鼠标板载配置")).child(hint(
                "将选中的本地配置写入鼠标时，保存按键、宏、DPI 档位和亮度。",
            ));
            for &slot in &board.slots {
                let active = Some(slot) == board.active;
                let name = board.slot_names.get(&slot).map_or_else(
                    || format!("槽位 {slot}"),
                    |name| format!("槽位 {slot} · {name}"),
                );
                let mut line = row()
                    .gap_2()
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .child(
                        option(
                            ("slot", slot as usize),
                            if active {
                                "当前槽位"
                            } else {
                                "切换到此槽"
                            },
                            active,
                        )
                        .disabled(busy || active)
                        .on_click(
                            cx.listener(move |ui, _, _, cx| ui.edit(Edit::SelectSlot(slot), cx)),
                        ),
                    );
                if let Some(p) = selected {
                    let id = p.id;
                    let save = Button::new(("save-slot", slot as usize))
                        .label("写入此槽")
                        .disabled(busy || board.error.is_some())
                        .on_click(cx.listener(move |ui, _, _, cx| {
                            if let Ok(p) = ui.state.library.profile(id) {
                                let prompt = format!(
                                    "把「{}」写入鼠标槽位 {slot}？会替换该槽的按键、DPI 和亮度。",
                                    p.name
                                );
                                ui.confirm = Some((prompt, Edit::StoreSlot { id, slot }));
                                cx.notify()
                            }
                        }));
                    line = line.child(save);
                }
                if board.managed_slots.contains(&slot) && !active {
                    let remove = Button::new(("remove-slot", slot as usize))
                        .label("删除槽位")
                        .disabled(busy)
                        .on_click(cx.listener(move |ui, _, _, cx| {
                            ui.confirm = Some((
                                format!("删除外设中心创建的板载槽位 {slot}？本地配置会保留。"),
                                Edit::RemoveSlot(slot),
                            ));
                            cx.notify();
                        }));
                    line = line.child(remove);
                }
                slots = slots.child(line);
            }
            if let Some(p) = selected
                && board.error.is_none()
                && let Some(slot) = (3..=6).find(|s| !board.slots.contains(s))
            {
                let id = p.id;
                let add = Button::new("new-slot")
                    .label("保存到空槽")
                    .disabled(busy)
                    .on_click(cx.listener(move |ui, _, _, cx| {
                        if let Ok(p) = ui.state.library.profile(id) {
                            let prompt = format!("将「{}」保存到空闲的板载槽位 {slot}？", p.name);
                            ui.confirm = Some((prompt, Edit::CreateSlot { id, slot }));
                            cx.notify();
                        }
                    }));
                slots = slots.child(
                    row()
                        .gap_3()
                        .child(add)
                        .child(hint("仅可删除本应用创建且未启用的槽位。")),
                );
            }
            if let Some(err) = &board.error {
                slots = slots.child(hint(err.clone()))
            }
            page = page.child(slots);
        }
        page
    }
}
