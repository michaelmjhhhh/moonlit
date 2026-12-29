use crate::{KEY_CONTEXT, workspace::Workspace};
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::dialog::{AlertDialog, Dialog, DialogEntrance};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::{ActiveTheme as _, Icon, Selectable as _, Sizable as _};
use gpui_kit::{
    App, BoxShadow, Context, Hsla, Keystroke, ParentElement as _, Rems, Styled as _, Window, black,
    div, point, prelude::FluentBuilder as _, px, rems, white,
};

pub(crate) const PANE_HEADER_REMS: f32 = 30. / 16.;
pub(crate) const TAB_HEIGHT_REMS: f32 = 35. / 16.;
pub(crate) const SIDEBAR_ROW_HEIGHT_REMS: f32 = 30. / 16.;
pub(crate) const SIDEBAR_ROW_RADIUS_REMS: f32 = 8. / 16.;
pub(crate) const SIDEBAR_INSET_REMS: f32 = 12. / 16.;

pub(crate) fn label_size() -> Rems {
    rems(13. / 16.)
}
pub(crate) fn status_size() -> Rems {
    rems(12. / 16.)
}
const DIVIDER_OPACITY: f32 = 0.22;

pub(crate) fn divider_color(cx: &Context<Workspace>) -> Hsla {
    cx.theme().muted_foreground.opacity(DIVIDER_OPACITY)
}

pub(crate) fn tab_outline(cx: &App) -> Hsla {
    cx.theme().input.opacity(0.65)
}

pub(crate) fn sidebar_icon_color(selected: bool, cx: &App) -> Hsla {
    let theme = cx.theme();
    if selected {
        theme.foreground
    } else {
        theme.sidebar_foreground.opacity(0.68)
    }
}

pub(crate) fn sidebar_is_translucent(window: &Window) -> bool {
    cfg!(target_os = "macos") && !window.is_fullscreen()
}

pub(crate) fn sidebar_field<T: gpui_kit::Styled>(field: T, window: &Window, cx: &App) -> T {
    if sidebar_is_translucent(window) {
        field
            .bg(cx.theme().sidebar_accent)
            .border_color(cx.theme().transparent)
    } else {
        field
    }
}

pub(crate) fn rename_glow(cx: &App) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: cx.theme().ring.opacity(0.16),
        offset: point(px(0.), px(0.)),
        blur_radius: px(3.),
        spread_radius: px(2.),
        inset: false,
    }]
}

pub(crate) fn sidebar_action(id: &'static str, window: &Window) -> Button {
    let button = Button::new(id);
    if sidebar_is_translucent(window) {
        button.ghost()
    } else {
        button.outline()
    }
}

pub(crate) fn sidebar_tool(button: Button, window: &Window, cx: &App) -> Button {
    if sidebar_is_translucent(window) {
        button.custom(
            ButtonCustomVariant::new(cx)
                .hover(cx.theme().list_hover)
                .active(cx.theme().list_active),
        )
    } else {
        button
    }
}

pub(crate) fn sunken_sidebar_bg(window: &Window, cx: &App) -> Hsla {
    let theme = cx.theme();
    if sidebar_is_translucent(window) {
        let opacity = if theme.is_dark() { 0.80 } else { 0.78 };
        theme.sidebar.opacity(opacity)
    } else {
        theme.sidebar
    }
}

pub(crate) fn plane_shadow(sliding_peak: f32, cx: &App) -> Vec<BoxShadow> {
    let dark = cx.theme().is_dark();
    let (hairline_opacity, slide_opacity) = if dark { (0.60, 0.24) } else { (0.08, 0.08) };
    let mut shadows = vec![BoxShadow {
        color: black().opacity(hairline_opacity),
        offset: point(px(-0.5), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(0.),
        inset: false,
    }];
    if sliding_peak > 0. {
        shadows.push(BoxShadow {
            color: black().opacity(slide_opacity * sliding_peak),
            offset: point(px(-3. * sliding_peak), px(0.)),
            blur_radius: px(8. * sliding_peak),
            spread_radius: px(-1.),
            inset: false,
        });
    }
    shadows
}

pub(crate) fn floating_surface_shadow(cx: &App) -> Vec<BoxShadow> {
    if cx.theme().is_dark() {
        vec![
            BoxShadow {
                color: white().opacity(0.14),
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(0.5),
                inset: false,
            },
            BoxShadow {
                color: black().opacity(0.48),
                offset: point(px(0.), px(10.)),
                blur_radius: px(20.),
                spread_radius: px(-6.),
                inset: false,
            },
        ]
    } else {
        vec![
            BoxShadow {
                color: black().opacity(0.08),
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(0.5),
                inset: false,
            },
            BoxShadow {
                color: black().opacity(0.05),
                offset: point(px(0.), px(2.)),
                blur_radius: px(4.),
                spread_radius: px(-1.),
                inset: false,
            },
            BoxShadow {
                color: black().opacity(0.11),
                offset: point(px(0.), px(8.)),
                blur_radius: px(16.),
                spread_radius: px(-4.),
                inset: false,
            },
        ]
    }
}

pub(crate) fn card_edge_shadow(cx: &App) -> Vec<BoxShadow> {
    if cx.theme().is_dark() {
        vec![
            BoxShadow {
                color: white().opacity(0.11),
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(0.5),
                inset: false,
            },
            BoxShadow {
                color: black().opacity(0.30),
                offset: point(px(0.), px(1.)),
                blur_radius: px(2.),
                spread_radius: px(0.),
                inset: false,
            },
        ]
    } else {
        vec![
            BoxShadow {
                color: black().opacity(0.08),
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(0.5),
                inset: false,
            },
            BoxShadow {
                color: black().opacity(0.04),
                offset: point(px(0.), px(1.)),
                blur_radius: px(2.),
                spread_radius: px(0.),
                inset: false,
            },
        ]
    }
}

pub(crate) fn segment_shadow(cx: &App) -> Vec<BoxShadow> {
    if cx.theme().is_dark() {
        Vec::new()
    } else {
        vec![
            BoxShadow {
                color: black().opacity(0.06),
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(0.5),
                inset: false,
            },
            BoxShadow {
                color: black().opacity(0.06),
                offset: point(px(0.), px(1.)),
                blur_radius: px(2.),
                spread_radius: px(0.),
                inset: false,
            },
        ]
    }
}

pub(crate) fn icon_button(
    id: &'static str,
    icon: impl Into<Icon>,
    label: &'static str,
    action: &dyn gpui_kit::Action,
    current: bool,
    cx: &Context<Workspace>,
) -> Button {
    icon_control(id, icon, label, current, cx).tooltip_with_action(label, action, Some(KEY_CONTEXT))
}

pub(crate) fn icon_control(
    id: &'static str,
    icon: impl Into<Icon>,
    label: &'static str,
    current: bool,
    cx: &Context<Workspace>,
) -> Button {
    Button::new(id)
        .small()
        .ghost()
        .size_6()
        .icon(icon.into().small())
        .selected(current)
        .when(!current, |this| {
            this.text_color(cx.theme().muted_foreground)
        })
        .accessibility_label(label)
}

pub(crate) fn badge_radius(window: &Window, cx: &App) -> gpui_kit::Pixels {
    (cx.theme().radius - window.rem_size() * 0.125).max(px(2.))
}

pub(crate) fn dialog_border(cx: &App) -> Hsla {
    cx.theme().input.opacity(0.65)
}

pub(crate) fn picker_footer_bg(cx: &App) -> Hsla {
    let theme = cx.theme();
    if theme.is_dark() {
        theme.background.opacity(0.45)
    } else {
        theme.muted
    }
}

pub(crate) fn style_dialog(dialog: Dialog, cx: &App) -> Dialog {
    dialog
        .entrance(DialogEntrance::FadeSlide)
        .bg(cx.theme().popover)
        .border_color(dialog_border(cx))
}

pub(crate) fn style_alert_dialog(alert: AlertDialog, window: &Window, cx: &App) -> AlertDialog {
    let rem = window.rem_size();
    let seat = (window.viewport_size().height * 0.24).max(rem * 4.);
    alert
        .entrance(DialogEntrance::FadeSlide)
        .width(rem * 26.)
        .margin_top(seat)
        .p_5()
        .bg(cx.theme().popover)
        .border_color(dialog_border(cx))
}

pub(crate) fn dialog_icon_badge(icon: impl Into<Icon>, tone: Hsla, cx: &App) -> gpui_kit::Div {
    let theme = cx.theme();
    let fill_opacity = if theme.is_dark() { 0.16 } else { 0.11 };
    let border_opacity = if theme.is_dark() { 0.28 } else { 0.20 };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size_9()
        .rounded(theme.radius_lg)
        .bg(tone.opacity(fill_opacity))
        .border_1()
        .border_color(tone.opacity(border_opacity))
        .text_color(tone)
        .child(icon.into().small())
}

pub(crate) fn picker_footer(cx: &App) -> gpui_kit::Div {
    let theme = cx.theme();
    div()
        .bg(picker_footer_bg(cx))
        .border_t_1()
        .border_color(theme.border)
        .rounded_b(theme.radius_lg - px(1.))
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x_3()
        .gap_y_1()
        .px_3p5()
        .min_h_9()
        .py_1p5()
        .text_xs()
        .text_color(theme.muted_foreground)
}

pub(crate) fn picker_kbd(kbd: Kbd, cx: &App) -> Kbd {
    let theme = cx.theme();
    kbd.outline()
        .bg(theme.popover)
        .border_color(dialog_border(cx))
        .text_color(theme.muted_foreground)
        .px_1p5()
}

pub(crate) fn picker_shortcut_hint(keys: &str, label: &'static str, cx: &App) -> gpui_kit::Div {
    let fg = cx.theme().muted_foreground;
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_1p5()
        .children(
            Keystroke::parse(keys)
                .ok()
                .map(|stroke| picker_kbd(Kbd::new(stroke), cx)),
        )
        .child(div().text_color(fg).child(label))
}
