use nyui::gpui::base::input::{InputAccessibility, InputEditorStyle, Textarea};
use nyui::gpui::base::{Switch, SwitchThumb, SwitchTrack};
use nyui::motion::{mix_color, transition};

use super::*;

pub(super) fn card() -> Card {
    Card::new().py(px(18.)).px(px(20.)).gap(px(14.))
}

pub(super) fn section(name: impl Into<SharedString>) -> Section {
    Section::new(name).py(px(18.)).px(px(20.)).gap(px(14.))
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
) -> impl IntoElement {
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
