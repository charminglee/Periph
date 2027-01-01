use std::sync::LazyLock;

use device_core::gamepad::Model;

use super::*;
use crate::desktop::overview::ProductCard;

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

pub(super) fn gamepad_overview(pad: &Gamepad, compact: bool, cx: &App) -> ProductCard {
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
    let wordmark = if pad.model.is_sony() {
        svg()
            .data(include_bytes!("../../../assets/playstation-wordmark.svg"))
            .id("playstation-wordmark")
            .debug_selector(|| "playstation-wordmark".to_owned())
            .role(Role::Image)
            .aria_label("PlayStation")
            .w(px(97.5))
            .h(px(19.5))
            .text_color(rgb(0x88B9FF))
            .into_any_element()
    } else {
        div()
            .font_family(theme::DISPLAY)
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(0x79C745))
            .text_size(px(19.))
            .line_height(px(14.))
            .child("XBOX")
            .into_any_element()
    };
    let info = match (&pad.connection, pad.transport) {
        (Connection::Missing, _) => "—",
        (_, Transport::Usb) => "USB · 有线连接",
        (_, Transport::Bluetooth) => "蓝牙 · 无线连接",
        (_, Transport::Unknown) => pad.transport.label(),
    };
    let (image, exact) = picture(pad);
    ProductCard {
        compact,
        wordmark,
        name: product.into(),
        info: info.into(),
        status: ProductCard::connection(&pad.connection, cx),
        image: img(image).object_fit(ObjectFit::Contain),
        image_share: 0.39,
        image_max: size(px(304.), px(212.)),
        illustration: !exact,
    }
}
