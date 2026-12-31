use nyui::UiConfig;
use nyui::theme::ThemeBuilder;
pub(super) use peripheral_center::theme::DISPLAY;
use peripheral_center::theme::theme_tokens;

pub fn config() -> UiConfig {
    UiConfig::with_theme(ThemeBuilder::from_tokens(&theme_tokens()).build())
}
