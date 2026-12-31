use nyui_lite::tokens::{Color, ThemeMode, ThemeTokens};

pub const DISPLAY: &str = "Segoe UI Variable Display";
pub const RAZER_GREEN: u32 = 0x44D62C;
pub const ATK_ORANGE: u32 = 0xFF4F00;

pub fn theme_tokens() -> ThemeTokens {
    let mut theme = ThemeTokens::new("periph", ThemeMode::Dark);
    theme.apply_accent(Color::rgb(0xFAFAFA));
    let c = &mut theme.colors;
    c.canvas = Color::rgb(0x0A0A0B);
    c.inverse_footer = Color::rgb(0x0C0C0D);
    c.inverse_surface = c.canvas;
    c.surface = Color::rgb(0x121214);
    c.surface_muted = Color::rgb(0x18181B);
    c.surface_hover = Color::rgb(0x202024);
    c.surface_pressed = Color::rgb(0x27272A);
    c.control_track = c.surface_pressed;
    c.control_thumb = Color::rgb(0x71717A);
    c.rule = Color::rgba(0xFFFFFF, 0.065);
    c.border = Color::rgba(0xFFFFFF, 0.11);
    c.input_border = Color::rgba(0xFFFFFF, 0.18);
    c.inverse_border = c.border;
    c.text = Color::rgb(0xF4F4F5);
    c.on_inverse = c.text;
    c.text_muted = Color::rgb(0xA1A1AA);
    c.on_inverse_muted = c.control_thumb;
    c.on_accent = Color::rgb(0x09090B);
    c.accent_hover = Color::rgb(0xE4E4E7);
    c.accent_pressed = Color::rgb(0xD4D4D8);
    c.highlight = c.surface_muted;
    c.on_highlight = c.text;
    c.success = Color::rgb(0x34D399);
    c.danger = Color::rgb(0xF87171);
    c.on_danger = c.on_accent;

    let ty = &mut theme.typography;
    ty.family = "Segoe UI Variable Text".into();
    ty.display_family = DISPLAY.into();
    ty.mono_family = "Cascadia Mono".into();
    ty.body.size = 12.;
    ty.body.line_height = 18.;
    ty.caption.line_height = 18.;
    ty.label.size = 14.;
    ty.label.line_height = 21.;
    ty.subtitle.size = 14.;
    ty.subtitle.line_height = 21.;
    ty.heading.size = 18.;
    ty.heading.line_height = 27.;
    ty.heading.weight = ty.semibold;

    let m = &mut theme.metrics;
    m.radius.sm = 8.;
    m.radius.md = 12.;
    m.radius.lg = 14.;
    m.spacing.xs = 2.;
    m.icon_size = 15.;
    m.control_height = 32.;
    m.control_height_sm = 28.;
    m.nav_item_height = 36.;
    m.switch_width = 38.;
    m.padding = 13.;
    theme
}
