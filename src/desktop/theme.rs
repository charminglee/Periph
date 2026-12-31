use nyui::UiConfig;
use nyui::theme::ThemeBuilder;
pub(super) use periph::theme::DISPLAY;
use periph::theme::theme_tokens;

pub fn config() -> UiConfig {
    UiConfig::with_theme(ThemeBuilder::from_tokens(&theme_tokens()).build())
}
