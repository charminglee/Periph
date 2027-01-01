use std::collections::HashMap;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context as _, Result, bail, ensure};
use device_core::{Appearance, DeviceImage};
use image::{DynamicImage, ImageDecoder, ImageFormat as Format, ImageReader};
use nyui::windows_shell::tray::window_hwnd;
use periph::platform::custom::{self, Customizations};
use periph::platform::programs::{FileKind, pick};
use sha2::{Digest, Sha256};

use super::*;

#[cfg(test)]
#[path = "../tests/desktop/customize.rs"]
mod tests;

fn import_photo(path: &Path, dir: &Path) -> Result<String> {
    const LIMIT: u64 = 32 * 1024 * 1024;
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= LIMIT as usize, "图片不能超过 32 MB");
    let (format, ext) = match image::guess_format(&bytes) {
        Ok(Format::Png) => (Format::Png, "png"),
        Ok(Format::Jpeg) => (Format::Jpeg, "jpg"),
        Ok(Format::WebP) => (Format::WebP, "webp"),
        _ => bail!("请选择 PNG、JPEG 或 WebP 图片"),
    };
    let mut decoder = ImageReader::with_format(Cursor::new(&bytes), format).into_decoder()?;
    let (w, h) = decoder.dimensions();
    ensure!(
        w.max(h) <= 16384 && decoder.total_bytes() <= 128 * 1024 * 1024,
        "图片尺寸过大"
    );
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    let mut thumbnail = Vec::new();
    image
        .thumbnail(84, 84)
        .write_to(&mut Cursor::new(&mut thumbnail), Format::Png)?;
    let file = format!("{:x}.{ext}", Sha256::digest(&bytes));
    fs::create_dir_all(dir)?;
    let path = dir.join(&file);
    for (target, bytes) in [(path.with_extension("thumb.png"), thumbnail), (path, bytes)] {
        let tmp = target.with_extension("new");
        fs::write(&tmp, bytes)?;
        fs::rename(tmp, target)?;
    }
    Ok(file)
}

struct NameEdit {
    device:   Device,
    input:    Entity<InputState>,
    alias:    Option<String>,
    debounce: Option<Task<()>>,
}

#[derive(Default)]
pub(super) struct Editor {
    dir:      Option<PathBuf>,
    saved:    Customizations,
    error:    Option<String>,
    name:     Option<NameEdit>,
    picking:  bool,
    gamepads: HashMap<u64, Appearance>,
    closing:  bool,
}

impl Editor {
    pub(super) fn new() -> Self {
        let dir = if cfg!(test) { None } else { custom::directory().ok() };
        let result = if let Some(dir) = &dir {
            Customizations::load(dir)
        } else {
            Ok(Customizations::default())
        };
        let error = result
            .as_ref()
            .err()
            .map(|e| format!("无法读取设备自定义配置，已保留原文件。{e:#}"));
        Self {
            dir,
            saved: result.unwrap_or_default(),
            error,
            ..Default::default()
        }
    }

    fn ready_to_close(&self) -> bool {
        self.closing && self.gamepads.is_empty() && !self.picking
    }
}

impl Periph {
    fn default_name(&self, device: Device) -> String {
        match device {
            Device::Mouse => {
                let model = if self.state.model.is_empty() {
                    vendor_razer::MODEL
                } else {
                    &self.state.model
                };
                format!("{model} 幻影白")
            },
            Device::Keyboard => vendor_atk::MODEL.into(),
            Device::Gamepad(id) => self
                .gamepads
                .get(id)
                .map_or_else(|| "手柄".into(), |pad| pad.default_name()),
        }
    }

    pub(super) fn appearance(&self, device: Device) -> Appearance {
        match device {
            Device::Mouse => self.custom.saved.mouse.clone(),
            Device::Keyboard => self.custom.saved.keyboard.clone(),
            Device::Gamepad(id) => self.custom.gamepads.get(&id).cloned().unwrap_or_else(|| {
                self.gamepads
                    .get(id)
                    .map_or_else(Appearance::default, |pad| Appearance {
                        alias: pad.alias.clone(),
                        image: pad.image.clone(),
                    })
            }),
        }
    }

    pub(super) fn display_name(&self, device: Device) -> String {
        if let Some(edit) = &self.custom.name
            && edit.device == device
            && self.device == device
            && self.customizing()
        {
            let value = Appearance {
                alias: edit.alias.clone(),
                image: None,
            };
            if value.validate().is_ok() {
                return value.alias.unwrap_or_else(|| self.default_name(device));
            }
        }
        if let Device::Gamepad(id) = device
            && !self.custom.gamepads.contains_key(&id)
            && let Some(pad) = self.gamepads.get(id)
        {
            return pad.name.clone();
        }
        self.appearance(device)
            .alias
            .unwrap_or_else(|| self.default_name(device))
    }

    pub(super) fn device_photo(&self, device: Device, thumbnail: bool) -> Img {
        let fallback = match device {
            Device::Mouse if thumbnail => self.thumbnail.clone(),
            Device::Mouse => self.mouse.clone(),
            Device::Keyboard if thumbnail => self.keyboard.thumbnail.clone(),
            Device::Keyboard => self.keyboard.hero.clone(),
            Device::Gamepad(id) => gamepad::picture(self.gamepads.get(id).unwrap()).0,
        };
        let image = self.appearance(device).image;
        let crop_mouse = device == Device::Mouse && !thumbnail && !self.customizing();
        let default_fit = move || {
            if crop_mouse {
                ObjectFit::Cover
            } else {
                ObjectFit::Contain
            }
        };
        let Some(image) = image else {
            return img(fallback).object_fit(default_fit());
        };
        let fit = if image.cover && !thumbnail {
            ObjectFit::Cover
        } else {
            ObjectFit::Contain
        };
        let Some(path) = self.custom.dir.as_ref().and_then(|dir| custom::image_path(dir, &image)) else {
            return img(fallback).object_fit(default_fit());
        };
        img(path).object_fit(fit).with_fallback(move || {
            img(fallback.clone())
                .object_fit(default_fit())
                .size_full()
                .into_any_element()
        })
    }

    fn pick_photo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let device = self.device;
        let Some(owner) = window_hwnd(window) else { return };
        let dir = self.custom.dir.clone();
        self.custom.picking = true;
        let (sender, receiver) = async_channel::bounded(1);
        std::thread::spawn(move || {
            let result = pick(owner, FileKind::Image).and_then(|paths| {
                paths
                    .first()
                    .map(|path| import_photo(Path::new(path), dir.as_deref().context("无法获取用户主目录")?))
                    .transpose()
            });
            let _ = sender.send_blocking(result);
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = receiver
                .recv()
                .await
                .context("文件选择器已关闭")
                .and_then(|result| result);
            let _ = this.update_in(cx, |ui, window, cx| {
                ui.custom.picking = false;
                match result {
                    Ok(Some(file)) => {
                        let mut value = ui.appearance(device);
                        let cover = value.image.is_some_and(|image| image.cover);
                        value.image = Some(DeviceImage { file, cover });
                        ui.save_custom(device, value, window, cx);
                    },
                    Ok(None) => {},
                    Err(e) => {
                        ui.custom.closing = false;
                        nyui::show_toast(window, cx, move || {
                            Toast::new("custom-pick-error", ToastKind::Error, format!("无法载入图片。{e:#}"))
                        });
                    },
                }
                ui.finish_custom_close(window);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn save_custom(&mut self, device: Device, value: Appearance, window: &mut Window, cx: &mut Context<Self>) {
        if value.validate().is_err() || value == self.appearance(device) {
            return;
        }
        if let Device::Gamepad(id) = device {
            self.custom.gamepads.insert(id, value);
            self.send_custom_changes(window, cx);
        } else if self.custom.error.is_none() {
            let mut next = self.custom.saved.clone();
            if device == Device::Mouse {
                next.mouse = value;
            } else {
                next.keyboard = value;
            }
            match self
                .custom
                .dir
                .as_deref()
                .context("无法获取用户主目录")
                .and_then(|dir| next.save(dir))
            {
                Ok(()) => self.custom.saved = next,
                Err(e) => {
                    self.custom.closing = false;
                    nyui::show_toast(window, cx, move || {
                        Toast::new("custom-error", ToastKind::Error, format!("保存失败。{e:#}"))
                    });
                },
            }
        }
        cx.notify();
    }

    fn send_custom_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        while self.gamepads.pending.is_none()
            && let Some((&id, value)) = self.custom.gamepads.iter().next()
        {
            if let Some(pad) = self.gamepads.get(id).filter(|p| !p.temporary) {
                if pad.alias == value.alias && pad.image == value.image {
                    self.custom.gamepads.remove(&id);
                    continue;
                }
                let command = GamepadCommand::Customize {
                    id,
                    appearance: value.clone(),
                };
                self.gamepads.submit(pad.generation, command, cx);
                if self.gamepads.pending.is_some() {
                    break;
                }
            }
            self.custom.gamepads.remove(&id);
            self.custom.closing = false;
            nyui::show_toast(window, cx, || {
                Toast::new("custom-error", ToastKind::Error, "手柄暂不可用，未能保存自定义设置")
            });
        }
    }

    pub(super) fn custom_reply(
        &mut self,
        command: &GamepadCommand,
        success: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let GamepadCommand::Customize { id, appearance } = command
            && self.custom.gamepads.get(id) == Some(appearance)
        {
            self.custom.gamepads.remove(id);
        }
        if !success {
            self.custom.closing = false;
        }
        self.send_custom_changes(window, cx);
        self.finish_custom_close(window);
    }

    fn save_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(edit) = &mut self.custom.name {
            edit.debounce = None;
            let device = edit.device;
            let alias = edit.alias.clone();
            let mut value = self.appearance(device);
            value.alias = alias;
            self.save_custom(device, value, window, cx);
        }
    }

    pub(super) fn leave_custom_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.custom.name.as_ref().is_some_and(|edit| edit.debounce.is_some()) {
            self.save_name(window, cx);
        }
        self.custom.name = None;
    }

    pub(super) fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.custom.closing = true;
        if self.custom.name.as_ref().is_some_and(|edit| edit.debounce.is_some()) {
            self.save_name(window, cx);
        }
        self.custom.ready_to_close()
    }

    fn finish_custom_close(&mut self, window: &mut Window) {
        if self.custom.ready_to_close() {
            window.remove_window();
        }
    }

    pub(super) fn customize_page(&mut self, compact: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let device = self.device;
        if let Device::Gamepad(id) = device
            && self.gamepads.get(id).is_none()
        {
            return column().mt(px(60.)).child(EmptyState::new("手柄已断开"));
        }
        let mut value = self.appearance(device);
        let default = self.default_name(device);
        if self.custom.name.as_ref().is_some_and(|edit| edit.device != device) {
            self.custom.name = None;
        }
        let edit = self.custom.name.get_or_insert_with(|| {
            let input = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(default.clone())
                    .default_value(value.alias.clone().unwrap_or_default())
            });
            cx.subscribe_in(&input, window, |ui, input, event: &InputEvent, window, cx| {
                let Some(edit) = ui.custom.name.as_mut().filter(|edit| edit.input == *input) else {
                    return;
                };
                match event {
                    InputEvent::Change => {
                        // 只记录已提交的文字，定时保存时输入法可能正在组合下一个字。
                        let text = input.read(cx).value();
                        let name = text.trim();
                        edit.alias = (!name.is_empty()).then(|| name.to_owned());
                        edit.debounce = Some(cx.spawn_in(window, async move |this, cx| {
                            cx.background_executor().timer(Duration::from_millis(350)).await;
                            let _ = this.update_in(cx, |ui, window, cx| ui.save_name(window, cx));
                        }));
                        cx.notify();
                    },
                    InputEvent::PressEnter { .. } | InputEvent::Blur => ui.save_name(window, cx),
                    _ => {},
                }
            })
            .detach();
            NameEdit {
                device,
                input,
                alias: value.alias.clone(),
                debounce: None,
            }
        });
        value.alias.clone_from(&edit.alias);
        let busy = self.custom.picking
            || self.custom.closing
            || match device {
                Device::Gamepad(id) => {
                    self.gamepads.get(id).is_none_or(|p| p.temporary)
                        || matches!(
                            self.gamepads.pending,
                            Some(GamepadCommand::Link { .. } | GamepadCommand::Unlink { .. })
                        )
                },
                _ => self.custom.error.is_some(),
            };
        let error = value.validate().err();
        let custom = value.image.is_some();
        let cover = value.image.as_ref().is_some_and(|img| img.cover);
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let count = value.alias.as_deref().unwrap_or_default().chars().count();
        let input = TextInput::new(&edit.input)
            .disabled(busy)
            .invalid(error.is_some())
            .trailing(
                hint(format!("{count}/32"), cx)
                    .font_family(theme.typography.mono_family.clone())
                    .when(error.is_some(), |el| el.text_color(c.danger)),
            );
        let help = match error {
            Some(error) => hint(error.to_string(), cx).text_color(c.danger),
            None => row()
                .min_w_0()
                .gap(px(4.))
                .child(
                    hint(format!("默认名称：{default}"), cx)
                        .debug_selector(|| "custom-default-name".to_owned())
                        .min_w_0()
                        .truncate(),
                )
                .child(
                    gpui::base::Button::new("copy-default-name")
                        .debug_selector(|| "copy-default-name".to_owned())
                        .accessibility_label("复制默认名称")
                        .size(theme.typography.caption.line_height)
                        .flex_shrink_0()
                        .cursor_pointer()
                        .rounded(theme.metrics.radius.sm)
                        .hover(|s| s.bg(c.surface_hover))
                        .active(|s| s.bg(c.surface_pressed))
                        .focus_visible(|s| s.shadow(theme.metrics.focus_ring(c.focus)))
                        .child(IconSource::from(IconName::Copy).render(theme.typography.caption.size, c.text_muted))
                        .on_click(move |_, window, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(default.clone()));
                            nyui::show_toast(window, cx, || {
                                Toast::new("default-name-copied", ToastKind::Success, "已复制默认名称")
                            });
                        }),
                ),
        };
        let fit = Segmented::new("custom-fit", cover)
            .label("图片显示方式")
            .rounded(px(8.))
            .options([("完整显示", false), ("填充裁切", true)])
            .disabled(busy || !custom)
            .on_change(cx.listener(move |ui, &cover, window, cx| {
                let mut value = ui.appearance(device);
                if let Some(image) = &mut value.image {
                    image.cover = cover;
                    ui.save_custom(device, value, window, cx);
                }
            }));
        let controls = row().justify_between().gap(px(12.)).flex_wrap().child(fit).child(
            row()
                .gap(px(8.))
                .child(
                    action_button("custom-reset", "恢复默认")
                        .icon(IconName::RotateCcw)
                        .disabled(!custom || busy)
                        .on_click(cx.listener(move |ui, _, window, cx| {
                            let mut value = ui.appearance(device);
                            value.image = None;
                            ui.save_custom(device, value, window, cx);
                        })),
                )
                .child(
                    primary_button("custom-pick", if custom { "更换图片" } else { "选择图片" })
                        .icon(IconName::FolderOpen)
                        .disabled(busy)
                        .on_click(cx.listener(|ui, _, window, cx| ui.pick_photo(window, cx))),
                ),
        );
        let preview = row()
            .debug_selector(|| "custom-preview".to_owned())
            .w_full()
            .h(px(if compact || window.viewport_size().height < px(680.) {
                164.
            } else {
                196.
            }))
            .rounded(theme.metrics.radius.md)
            .bg(rgb(0x111111))
            .border_1()
            .border_color(c.rule)
            .overflow_hidden()
            .when(!cover, |el| el.p(CARD_Y))
            .child(
                self.device_photo(device, false)
                    .debug_selector(|| "custom-photo".to_owned())
                    .size_full()
                    .role(Role::Image)
                    .aria_label("设备外观图预览"),
            );
        let warning = match device {
            Device::Gamepad(id) => self
                .gamepads
                .get(id)
                .filter(|pad| pad.temporary)
                .map(|_| "暂时无法确认手柄身份，重新连接后才能保存自定义设置。".to_owned()),
            _ => self.custom.error.clone(),
        };
        column()
            .gap(CARD_GAP)
            .when_some(warning, |el, warning| {
                el.child(InlineNotice::new("custom-warning", warning))
            })
            .child(
                section("设备名称").child(
                    column()
                        .gap(px(8.))
                        .child(div().debug_selector(|| "custom-name".to_owned()).child(input))
                        .child(help),
                ),
            )
            .child(section("设备外观图").child(preview).child(controls))
    }
}
