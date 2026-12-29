use nyui::UiConfig;
use nyui::gpui::{FontWeight, px, rgb};
use nyui::theme::ThemeBuilder;

pub fn config() -> UiConfig {
    let theme = ThemeBuilder::dark("peripheral")
        .accent(rgb(0xFAFAFA))
        .colors(|c| {
            c.canvas = rgb(0x0A0A0B).into();
            c.inverse_footer = rgb(0x0C0C0D).into();
            c.inverse_surface = rgb(0x111111).into();
            c.surface = rgb(0x121214).into();
            c.surface_muted = rgb(0x18181B).into();
            c.surface_hover = rgb(0x202024).into();
            c.surface_pressed = rgb(0x27272A).into();
            c.control_track = c.surface_pressed;
            c.control_thumb = rgb(0x71717A).into();
            c.rule = c.accent.opacity(0.065);
            c.border = c.accent.opacity(0.11);
            c.input_border = c.accent.opacity(0.18);
            c.text = rgb(0xF4F4F5).into();
            c.text_muted = rgb(0xA1A1AA).into();
            c.on_inverse_muted = c.control_thumb;
            c.on_accent = rgb(0x09090B).into();
            c.accent_hover = rgb(0xE4E4E7).into();
            c.accent_pressed = rgb(0xD4D4D8).into();
            c.highlight = c.surface_muted;
            c.on_highlight = c.text;
            c.success = rgb(0x34D399).into();
            c.danger = rgb(0xF87171).into();
            c.on_danger = c.on_accent;
        })
        .typography(|ty| {
            ty.family = "Microsoft YaHei UI".into();
            ty.mono_family = "Cascadia Mono".into();
            ty.body.size = px(13.);
            ty.body.line_height = px(20.);
            ty.label.size = px(14.);
            ty.subtitle.size = px(14.);
            ty.heading.size = px(18.);
            ty.heading.weight = FontWeight::SEMIBOLD;
        })
        .metrics(|m| {
            m.radius.sm = px(8.);
            m.radius.md = px(10.);
            m.radius.lg = px(14.);
            m.spacing.xs = px(2.);
            m.icon_size = px(15.);
            m.control_height = px(34.);
            m.control_height_sm = px(28.);
            m.nav_item_height = px(36.);
            m.switch_width = px(38.);
            m.padding = px(18.);
        })
        .build();
    UiConfig::with_theme(theme)
}
