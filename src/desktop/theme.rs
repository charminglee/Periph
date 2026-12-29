use nyui::UiConfig;
use nyui::gpui::{FontWeight, px, rgb, white};
use nyui::theme::ThemeBuilder;

pub(super) const DISPLAY: &str = "Segoe UI Variable Display";

pub fn config() -> UiConfig {
    let theme = ThemeBuilder::dark("peripheral")
        .accent(rgb(0xFAFAFA))
        .colors(|c| {
            c.canvas = rgb(0x0A0A0B).into();
            c.inverse_footer = rgb(0x0C0C0D).into();
            c.inverse_surface = c.canvas;
            c.surface = rgb(0x121214).into();
            c.surface_muted = rgb(0x18181B).into();
            c.surface_hover = rgb(0x202024).into();
            c.surface_pressed = rgb(0x27272A).into();
            c.control_track = c.surface_pressed;
            c.control_thumb = rgb(0x71717A).into();
            c.rule = white().opacity(0.065);
            c.border = white().opacity(0.11);
            c.input_border = white().opacity(0.18);
            c.inverse_border = c.border;
            c.text = rgb(0xF4F4F5).into();
            c.on_inverse = c.text;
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
            ty.family = "Segoe UI Variable Text".into();
            ty.mono_family = "Cascadia Mono".into();
            ty.body.size = px(12.);
            ty.body.line_height = px(18.);
            ty.caption.line_height = px(18.);
            ty.label.size = px(14.);
            ty.label.line_height = px(21.);
            ty.subtitle.size = px(14.);
            ty.subtitle.line_height = px(21.);
            ty.heading.size = px(18.);
            ty.heading.line_height = px(27.);
            ty.heading.weight = FontWeight::SEMIBOLD;
        })
        .metrics(|m| {
            m.radius.sm = px(8.);
            m.radius.md = px(12.);
            m.radius.lg = px(14.);
            m.spacing.xs = px(2.);
            m.icon_size = px(15.);
            m.control_height = px(32.);
            m.control_height_sm = px(28.);
            m.nav_item_height = px(36.);
            m.switch_width = px(38.);
            m.padding = px(13.);
        })
        .build();
    UiConfig::with_theme(theme)
}
