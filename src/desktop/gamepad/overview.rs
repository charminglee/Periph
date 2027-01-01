use std::sync::LazyLock;

use device_core::gamepad::Model;

use super::*;
use crate::desktop::overview::{connection_label, device_info, product_card};

pub(super) fn picture(pad: &Gamepad) -> (Arc<Image>, bool) {
    macro_rules! photo {
        ($format:ident, $file:literal) => {{
            static IMAGE: LazyLock<Arc<Image>> = LazyLock::new(|| {
                Arc::new(Image::from_bytes(
                    ImageFormat::$format,
                    include_bytes!(concat!("../../../assets/gamepads/", $file)).to_vec(),
                ))
            });
            Arc::clone(&IMAGE)
        }};
    }

    let code = pad.color_code.as_deref();
    let image = match pad.model {
        Model::XboxSeries => return (photo!(Webp, "xbox-series.webp"), false),
        Model::XboxElite2 => return (photo!(Webp, "xbox-elite-2.webp"), false),
        Model::XboxOneS => return (photo!(Webp, "xbox-one-s.webp"), false),
        Model::DualSense => match code {
            Some("01") => photo!(Webp, "dualsense-01.webp"),
            Some("02") => photo!(Webp, "dualsense-02.webp"),
            Some("03") => photo!(Webp, "dualsense-03.webp"),
            Some("04") => photo!(Webp, "dualsense-04.webp"),
            Some("05") => photo!(Webp, "dualsense-05.webp"),
            Some("06") => photo!(Webp, "dualsense-06.webp"),
            Some("07") => photo!(Webp, "dualsense-07.webp"),
            Some("08") => photo!(Webp, "dualsense-08.webp"),
            Some("09") => photo!(Webp, "dualsense-09.webp"),
            Some("10") => photo!(Webp, "dualsense-10.webp"),
            Some("11") => photo!(Webp, "dualsense-11.webp"),
            Some("12") => photo!(Webp, "dualsense-12.webp"),
            Some("13") => photo!(Webp, "dualsense-13.webp"),
            Some("14") => photo!(Webp, "dualsense-14.webp"),
            Some("15") => photo!(Webp, "dualsense-15.webp"),
            Some("30") => photo!(Png, "dualsense-30.png"),
            Some("Z1") => photo!(Png, "dualsense-z1.png"),
            Some("Z2") => photo!(Png, "dualsense-z2.png"),
            Some("Z3") => photo!(Webp, "dualsense-z3.webp"),
            Some("Z4") => photo!(Png, "dualsense-z4.png"),
            Some("Z5") => photo!(Webp, "dualsense-z5.webp"),
            Some("Z6") => photo!(Webp, "dualsense-z6.webp"),
            Some("Z7") => photo!(Webp, "dualsense-z7.webp"),
            Some("Z8") => photo!(Webp, "dualsense-z8.webp"),
            Some("ZA") => photo!(Webp, "dualsense-za.webp"),
            Some("ZB") => photo!(Webp, "dualsense-zb.webp"),
            Some("ZC") => photo!(Png, "dualsense-zc.png"),
            Some("ZD") => photo!(Webp, "dualsense-zd.webp"),
            Some("ZE") => photo!(Png, "dualsense-ze.png"),
            Some("ZF") => photo!(Webp, "dualsense-zf.webp"),
            Some("ZH") => photo!(Webp, "dualsense-zh.webp"),
            Some("ZI") => photo!(Webp, "dualsense-zi.webp"),
            Some("ZJ") => photo!(Webp, "dualsense-zj.webp"),
            Some("ZK") => photo!(Webp, "dualsense-zk.webp"),
            Some("ZM") => photo!(Webp, "dualsense-zm.webp"),
            _ => return (photo!(Webp, "dualsense-00.webp"), code == Some("00")),
        },
    };
    (image, true)
}

pub(in crate::desktop) fn thumbnail(pad: &Gamepad) -> Img {
    img(picture(pad).0).object_fit(ObjectFit::Contain)
}

pub(super) fn gamepad_overview(pad: &Gamepad, compact: bool, cx: &App) -> Card {
    let c = ThemeManager::current(cx).colors;
    let limited = pad
        .color_code
        .as_deref()
        .is_some_and(|s| s == "30" || s.starts_with('Z'));
    let mut product = pad
        .product_name
        .as_deref()
        .unwrap_or_else(|| pad.model.label())
        .to_owned();
    if let Some(edition) = pad.edition.as_deref()
        && limited
        && !product.ends_with(edition)
    {
        product.push(' ');
        product.push_str(edition);
    }
    let (brand, color) = if pad.model.is_sony() {
        ("PlayStation", 0x88B9FF)
    } else {
        ("XBOX", 0x79C745)
    };
    let (state, tone, status_color) = match pad.connection {
        Connection::Online => ("已连接", StatusTone::Success, c.success),
        Connection::Missing => ("已断开", StatusTone::Info, c.text_muted),
        Connection::Unresponsive => ("暂不可用", StatusTone::Warning, c.warning),
    };
    let (image, exact) = picture(pad);
    let caption = if exact {
        product.clone()
    } else {
        format!("{} 型号示意图", pad.model.label())
    };
    product_card(compact)
        .min_h(px(if compact { 222. } else { 252. }))
        .child(
            device_info(
                compact,
                div()
                    .debug_selector(|| "gamepad-wordmark".to_owned())
                    .font_family(theme::DISPLAY)
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(color))
                    .text_size(px(15.))
                    .line_height(px(14.))
                    .child(brand),
            )
            .self_center()
            .pt(px(0.))
            .child(
                div()
                    .debug_selector(|| product.clone())
                    .max_w_full()
                    .mt(px(10.))
                    .mb(px(8.))
                    .font_family(theme::DISPLAY)
                    .text_size(px(if compact { 24. } else { 30. }))
                    .line_height(relative(1.2))
                    .font_weight(FontWeight::BOLD)
                    .child(product),
            )
            .when(pad.connection != Connection::Missing, |el| {
                let transport = match pad.transport {
                    Transport::Usb => "USB · 有线连接",
                    Transport::Bluetooth => "蓝牙 · 无线连接",
                    Transport::Unknown => pad.transport.label(),
                };
                el.child(connection_label(transport, cx).debug_selector(|| transport.to_owned()))
            })
            .child(
                row()
                    .mt(px(24.))
                    .gap(px(8.))
                    .child(StatusDot::new("gamepad-status", state).tone(tone))
                    .child(
                        hint(state, cx)
                            .text_color(status_color)
                            .debug_selector(|| state.to_owned()),
                    ),
            ),
        )
        .child(
            column()
                .flex_shrink_0()
                .items_center()
                .w(relative(0.44))
                .child(
                    img(image)
                        .object_fit(ObjectFit::Contain)
                        .id("gamepad-photo")
                        .debug_selector(|| "gamepad-photo".to_owned())
                        .role(Role::Image)
                        .aria_label(caption)
                        .w_full()
                        .h(px(if compact { 164. } else { 196. })),
                )
                .when(!exact, |el| {
                    el.child(
                        hint("型号示意图", cx)
                            .debug_selector(|| "gamepad-model-image".to_owned())
                            .text_size(px(11.)),
                    )
                }),
        )
}
