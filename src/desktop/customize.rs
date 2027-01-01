use std::collections::HashMap;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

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

struct Photo {
    file:      String,
    original:  Arc<Image>,
    thumbnail: Vec<u8>,
}

impl Photo {
    fn read(path: &Path) -> Result<Self> {
        const LIMIT: u64 = 32 * 1024 * 1024;
        let mut bytes = Vec::new();
        fs::File::open(path)?.take(LIMIT + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= LIMIT as usize, "图片不能超过 32 MB");
        let (format, ext, kind) = match image::guess_format(&bytes) {
            Ok(Format::Png) => (Format::Png, "png", ImageFormat::Png),
            Ok(Format::Jpeg) => (Format::Jpeg, "jpg", ImageFormat::Jpeg),
            Ok(Format::WebP) => (Format::WebP, "webp", ImageFormat::Webp),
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
        Ok(Self {
            file: format!("{:x}.{ext}", Sha256::digest(&bytes)),
            original: Arc::new(Image::from_bytes(kind, bytes)),
            thumbnail,
        })
    }

    fn save(&self, dir: &Path) -> Result<()> {
        fs::create_dir_all(dir)?;
        let path = dir.join(&self.file);
        for (target, bytes) in [
            (path.with_extension("thumb.png"), self.thumbnail.as_slice()),
            (path, self.original.bytes()),
        ] {
            let tmp = target.with_extension("new");
            fs::write(&tmp, bytes)?;
            fs::rename(tmp, target)?;
        }
        Ok(())
    }
}

struct Draft {
    name:    Entity<InputState>,
    image:   Option<DeviceImage>,
    picked:  Option<Photo>,
    picking: bool,
}

impl Draft {
    fn value(&self, cx: &App) -> Appearance {
        let text = self.name.read(cx).value();
        let name = text.trim();
        Appearance {
            alias: (!name.is_empty()).then(|| name.to_owned()),
            image: self.image.clone(),
        }
    }
}

pub(super) struct Editor {
    dir:    Option<PathBuf>,
    saved:  Customizations,
    error:  Option<String>,
    drafts: HashMap<Device, Draft>,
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
            drafts: HashMap::new(),
        }
    }

    pub(super) fn finish(&mut self, device: Device, message: String, window: &mut Window, cx: &mut Context<Periph>) {
        self.drafts.remove(&device);
        nyui::show_toast(window, cx, move || {
            Toast::new("custom-saved", ToastKind::Success, message.clone())
        });
        cx.notify();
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

    fn saved_appearance(&self, device: Device) -> Appearance {
        match device {
            Device::Mouse => self.custom.saved.mouse.clone(),
            Device::Keyboard => self.custom.saved.keyboard.clone(),
            Device::Gamepad(id) => self
                .gamepads
                .get(id)
                .map_or_else(Appearance::default, |pad| Appearance {
                    alias: pad.alias.clone(),
                    image: pad.image.clone(),
                }),
        }
    }

    fn preview(&self, device: Device) -> Option<&Draft> {
        self.custom
            .drafts
            .get(&device)
            .filter(|_| self.device == device && self.customizing())
    }

    pub(super) fn display_name(&self, device: Device, cx: &App) -> String {
        if let Some(draft) = self.preview(device) {
            let value = draft.value(cx);
            if value.validate().is_ok() {
                return value.alias.unwrap_or_else(|| self.default_name(device));
            }
        }
        if let Device::Gamepad(id) = device
            && let Some(pad) = self.gamepads.get(id)
        {
            return pad.name.clone();
        }
        self.saved_appearance(device)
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
        let preview = self.preview(device);
        let image = match preview {
            Some(draft) => draft.image.clone(),
            None => self.saved_appearance(device).image,
        };
        let crop_mouse = device == Device::Mouse && !thumbnail && preview.is_none();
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
        if let Some(photo) = preview.and_then(|d| d.picked.as_ref()) {
            return img(photo.original.clone()).object_fit(fit);
        }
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
        let Some(draft) = self.custom.drafts.get_mut(&device) else {
            return;
        };
        draft.picking = true;
        let (sender, receiver) = async_channel::bounded(1);
        std::thread::spawn(move || {
            let result = pick(owner, FileKind::Image)
                .and_then(|paths| paths.first().map(|path| Photo::read(Path::new(path))).transpose());
            let _ = sender.send_blocking(result);
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = receiver
                .recv()
                .await
                .context("文件选择器已关闭")
                .and_then(|result| result);
            let _ = this.update_in(cx, |ui, window, cx| {
                let Some(draft) = ui.custom.drafts.get_mut(&device) else {
                    return;
                };
                draft.picking = false;
                match result {
                    Ok(Some(photo)) => {
                        draft.image = Some(DeviceImage {
                            file:  photo.file.clone(),
                            cover: draft.image.as_ref().is_some_and(|image| image.cover),
                        });
                        draft.picked = Some(photo);
                    },
                    Ok(None) => {},
                    Err(e) => nyui::show_toast(window, cx, move || {
                        Toast::new("custom-pick-error", ToastKind::Error, format!("无法载入图片。{e:#}"))
                    }),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn custom_busy(&self) -> bool {
        if self.custom.drafts.get(&self.device).is_some_and(|d| d.picking) {
            return true;
        }
        match self.device {
            Device::Gamepad(id) => self.gamepads.pending.is_some() || self.gamepads.get(id).is_none_or(|p| p.temporary),
            _ => self.custom.error.is_some(),
        }
    }

    fn save_custom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let device = self.device;
        if !self.customizing() {
            return;
        }
        let Some(draft) = self.custom.drafts.get(&device) else {
            return;
        };
        let appearance = draft.value(cx);
        if self.custom_busy() || appearance.validate().is_err() || appearance == self.saved_appearance(device) {
            return;
        }
        let save = || -> Result<()> {
            let dir = self.custom.dir.as_deref();
            if let Some(photo) = self.custom.drafts.get(&device).and_then(|d| d.picked.as_ref()) {
                photo
                    .save(dir.context("无法获取用户主目录")?)
                    .context("无法保存设备图片")?;
            }
            match device {
                Device::Gamepad(id) => {
                    let pad = self.gamepads.get(id).context("手柄已断开")?;
                    self.gamepads
                        .submit(pad.generation, GamepadCommand::Customize { id, appearance }, cx);
                },
                Device::Keyboard | Device::Mouse => {
                    let mut next = self.custom.saved.clone();
                    if device == Device::Mouse {
                        next.mouse = appearance;
                    } else {
                        next.keyboard = appearance;
                    }
                    next.save(dir.context("无法获取用户主目录")?)?;
                    self.custom.saved = next;
                    self.custom.finish(device, "自定义设置已保存".into(), window, cx);
                },
            }
            Ok(())
        };
        if let Err(e) = save() {
            nyui::show_toast(window, cx, move || {
                Toast::new("custom-error", ToastKind::Error, format!("保存失败。{e:#}"))
            });
        }
    }

    pub(super) fn customize_page(
        &mut self,
        actions: &mut Option<AnyElement>,
        compact: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let device = self.device;
        if let Device::Gamepad(id) = device
            && self.gamepads.get(id).is_none()
        {
            return column().mt(px(60.)).child(EmptyState::new("手柄已断开"));
        }
        let saved = self.saved_appearance(device);
        let default = self.default_name(device);
        let draft = self.custom.drafts.entry(device).or_insert_with(|| {
            let name = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(default.clone())
                    .default_value(saved.alias.clone().unwrap_or_default())
            });
            cx.subscribe_in(
                &name,
                window,
                move |ui, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => cx.notify(),
                    InputEvent::PressEnter { .. } if ui.device == device => ui.save_custom(window, cx),
                    _ => {},
                },
            )
            .detach();
            Draft {
                name,
                image: saved.image.clone(),
                picked: None,
                picking: false,
            }
        });
        let name = draft.name.clone();
        let value = draft.value(cx);
        let dirty = value != saved;
        let busy = self.custom_busy();
        let error = value.validate().err();
        let custom = value.image.is_some();
        let cover = value.image.as_ref().is_some_and(|img| img.cover);
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        *actions = Some(
            row()
                .gap(px(8.))
                .child(
                    action_button("custom-cancel", "取消")
                        .disabled(!dirty || busy)
                        .on_click(cx.listener(move |ui, _, _, cx| {
                            ui.custom.drafts.remove(&device);
                            cx.notify();
                        })),
                )
                .child(
                    primary_button("custom-save", "保存")
                        .disabled(!dirty || busy || error.is_some())
                        .on_click(cx.listener(|ui, _, window, cx| ui.save_custom(window, cx))),
                )
                .into_any_element(),
        );
        let count = value.alias.as_deref().unwrap_or_default().chars().count();
        let input = TextInput::new(&name).disabled(busy).invalid(error.is_some()).trailing(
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
            .on_change(cx.listener(move |ui, &cover, _, cx| {
                if let Some(image) = ui.custom.drafts.get_mut(&device).and_then(|draft| draft.image.as_mut()) {
                    image.cover = cover;
                    cx.notify();
                }
            }));
        let controls = row().justify_between().gap(px(12.)).flex_wrap().child(fit).child(
            row()
                .gap(px(8.))
                .child(
                    Button::new("custom-reset")
                        .label("恢复默认")
                        .icon(IconName::RotateCcw)
                        .variant(ButtonVariant::Ghost)
                        .disabled(!custom || busy)
                        .on_click(cx.listener(move |ui, _, _, cx| {
                            if let Some(draft) = ui.custom.drafts.get_mut(&device) {
                                draft.image = None;
                                draft.picked = None;
                                cx.notify();
                            }
                        })),
                )
                .child(
                    action_button("custom-pick", if custom { "更换图片" } else { "选择图片" })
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
