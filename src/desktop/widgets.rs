use nyui::gpui::base::input::{InputAccessibility, InputEditorStyle, Textarea};
use nyui::gpui::base::{Switch, SwitchThumb, SwitchTrack};
use nyui::motion::{mix_color, transition};

use super::*;

pub(super) const CARD_X: Pixels = px(20.);
pub(super) const CARD_Y: Pixels = px(18.);
pub(super) const CARD_GAP: Pixels = px(14.);

pub(super) fn card() -> Card {
    Card::new().py(CARD_Y).px(CARD_X).gap(CARD_GAP)
}

pub(super) fn section(name: impl Into<SharedString>) -> Section {
    Section::new(name).py(CARD_Y).px(CARD_X).gap(CARD_GAP)
}

pub(super) fn title_help(label: &'static str, text: &'static str, cx: &App) -> gpui::base::Popover {
    let theme = ThemeManager::current(cx);
    let c = theme.colors;
    gpui::base::Popover::new(label)
        .offset(px(4.))
        .trigger(
            gpui::base::Button::new("help")
                .debug_selector(|| label.to_owned())
                .accessibility_label(label)
                .size(px(20.))
                .cursor_pointer()
                .rounded(theme.metrics.radius.sm)
                .hover(|s| s.bg(c.surface_hover))
                .focus_visible(|s| s.shadow(theme.metrics.focus_ring(c.focus)))
                .child(IconSource::from(IconName::Info).render(px(14.), c.text_muted)),
        )
        .content(move |_, _, cx| {
            popup_menu_surface(&theme, px(0.), 1., false, hint(text, cx))
                .debug_selector(|| format!("{label}-content"))
                .w(px(320.))
                .p(px(12.))
        })
}

pub(super) fn action_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id).label(label).token_override(ButtonOverride {
        background: Some(rgb(0x18181B).into()),
        ..Default::default()
    })
}

pub(super) fn primary_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id).label(label).variant(ButtonVariant::Primary)
}

pub(super) fn chip(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    disabled: bool,
    cx: &App,
) -> gpui::base::Button {
    let id = id.into();
    let label = label.into();
    let theme = ThemeManager::current(cx);
    let c = theme.colors;
    gpui::base::Button::new(id.clone())
        .debug_selector(|| id.to_string())
        .accessibility_label(label.clone())
        .aria_toggled(active.into())
        .disabled(disabled)
        .flex_shrink_0()
        .max_w_full()
        .h(px(32.))
        .px(px(11.))
        .rounded(theme.metrics.radius.sm)
        .border_1()
        .border_color(if active { c.accent } else { c.rule })
        .bg(if active { c.accent } else { rgb(0x151518).into() })
        .text_size(px(12.))
        .line_height(px(18.))
        .text_color(if active { c.on_accent } else { c.text_muted })
        .when(active, |el| el.font_weight(FontWeight::SEMIBOLD))
        .when(disabled, |el| el.opacity(0.35))
        .when(!disabled, |el| {
            el.cursor_pointer()
                .focus_visible(|s| s.shadow(theme.metrics.focus_ring(c.focus)))
                .hover(move |s| {
                    if active {
                        s.bg(c.accent_hover).border_color(c.accent_hover)
                    } else {
                        s.bg(c.surface_muted).border_color(c.border).text_color(c.text)
                    }
                })
        })
        .child(div().min_w_0().truncate().child(label))
}

pub(super) fn pill(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    disabled: bool,
    cx: &App,
) -> gpui::base::Button {
    chip(id, label, active, disabled, cx)
        .rounded_full()
        .px(px(10.))
        .h(px(30.))
        .when(!active, |el| el.font_weight(FontWeight::MEDIUM))
}

pub(super) fn choice_group(
    id: impl Into<ElementId>,
    label: &'static str,
    buttons: impl IntoIterator<Item=gpui::base::Button>,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let id = id.into();
    let mut group = row()
        .id(id.clone())
        .role(Role::Group)
        .aria_label(label)
        .debug_selector(|| id.to_string());
    let mut handles = Vec::new();
    for (index, button) in buttons.into_iter().enumerate() {
        let focus = window
            .use_keyed_state((id.clone(), format!("option-{index}")), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let disabled = button.is_disabled();
        group = group.child(button.track_focus(&focus));
        if !disabled {
            handles.push(focus);
        }
    }
    group.on_key_down(move |event, window, cx| {
        if event.keystroke.modifiers.modified() || window.default_prevented() {
            return;
        }
        if let Some(index) = handles.iter().position(|h| h.is_focused(window)) {
            let step = match event.keystroke.key.as_str() {
                "right" => 1,
                "left" => handles.len() - 1,
                _ => return,
            };
            window.focus(&handles[(index + step) % handles.len()], cx);
            cx.stop_propagation();
        }
    })
}

pub(super) fn slider_row(label: &'static str, readout: Div, slider: Slider, cx: &App) -> Div {
    column()
        .min_w_0()
        .debug_selector(|| label.to_owned())
        .child(
            row()
                .justify_between()
                .child(
                    div()
                        .text_color(ThemeManager::current(cx).colors.text_muted)
                        .child(label),
                )
                .child(readout),
        )
        .child(div().mx(px(-5.)).mt(px(4.)).mb(px(-8.)).child(slider))
}

#[derive(IntoElement)]
struct SwitchFace(bool);

impl RenderOnce for SwitchFace {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let m = &theme.metrics;
        let t = transition(
            "checked",
            f32::from(self.0),
            theme.motion.slide.transition(),
            window,
            cx,
        );
        SwitchTrack::new("track")
            .checked(self.0)
            .flex()
            .items_center()
            .w(m.switch_width)
            .h(m.switch_height)
            .rounded_full()
            .border_1()
            .border_color(mix_color(c.border, c.accent, t))
            .bg(mix_color(c.canvas, c.accent, t))
            .child(
                SwitchThumb::new(self.0)
                    .ml(px(2.) + (m.switch_width - m.switch_height) * t)
                    .size(px(14.))
                    .rounded_full()
                    .bg(mix_color(c.control_thumb, c.on_accent, t)),
            )
    }
}

pub(super) fn switch(
    id: &'static str,
    label: &'static str,
    on: bool,
    disabled: bool,
    change: impl Fn(&bool, &mut Window, &mut App)+'static,
) -> Switch {
    Switch::new(id)
        .debug_selector(|| id.to_owned())
        .accessibility_label(label)
        .checked(on)
        .disabled(disabled)
        .flex_shrink_0()
        .rounded_full()
        .when(disabled, |s| s.opacity(0.5))
        .when(!disabled, |s| {
            s.cursor_pointer().hover(|s| s.opacity(0.85)).focus_visible(|s| {
                s.shadow(vec![
                    BoxShadow::new(px(0.), px(0.), white().opacity(0.55)).spread_radius(px(2.)),
                ])
            })
        })
        .child(SwitchFace(on))
        .on_change(move |next, _, window, cx| {
            cx.stop_propagation();
            change(&next, window, cx);
        })
}

pub(super) fn library_editor(
    state: &Entity<TextareaState>,
    label: &'static str,
    disabled: bool,
    cx: &mut App,
) -> impl IntoElement+Styled {
    let theme = ThemeManager::current(cx);
    let c = theme.colors;
    let focus = state.update(cx, |input, cx| {
        input.set_disabled(disabled, cx);
        input.set_accessibility(InputAccessibility::new(Some(Role::MultilineTextInput)).with_label(Some(label.into())));
        input.set_editor_style(InputEditorStyle {
            foreground: c.text,
            muted_foreground: c.on_inverse_muted,
            selection: c.selection,
            caret: c.text,
            background: c.canvas,
            ..Default::default()
        });
        input.focus_handle(cx).tab_stop(!disabled)
    });
    row()
        .id(("text-area", state.entity_id()))
        .debug_selector(|| label.to_owned())
        .w_full()
        .h(px(150.))
        .px(px(10.))
        .py(px(7.))
        .rounded(theme.metrics.radius.sm)
        .border_1()
        .border_color(c.border)
        .bg(c.canvas)
        .font_family(theme.typography.mono_family.clone())
        .text_size(px(12.))
        .line_height(px(19.2))
        .when(disabled, |el| el.opacity(theme.elevation.disabled_opacity))
        .when(!disabled, |el| {
            el.cursor_text().in_focus(|s| s.border_color(c.focus)).on_mouse_down(
                MouseButton::Left,
                move |_, window, cx| {
                    if !window.default_prevented() && !focus.is_focused(window) {
                        window.focus(&focus, cx);
                    }
                },
            )
        })
        .child(Textarea::new(state))
}
