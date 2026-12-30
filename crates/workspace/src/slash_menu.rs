use gpui_kit::component::input::{EditorState, Enter};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _};
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, Entity, FontWeight,
    GlobalElementId, HighlightStyle, InspectorElementId, InteractiveElement as _, IntoElement,
    LayoutId, MouseButton, ParentElement as _, Pixels, SharedString, Size, Style, Styled as _,
    StyledText, TextRun, WeakEntity, Window, deferred, div, point, prelude::FluentBuilder as _,
    relative, rems,
};

use crate::chrome;
use crate::slash_commands::SlashMenu;

const LIST_WIDTH_REMS: f32 = 17.5;
const PREVIEW_MIN_WIDTH_REMS: f32 = 13.5;
const PREVIEW_MAX_WIDTH_REMS: f32 = 18.5;
const MENU_GAP_REMS: f32 = 0.5;
const VIEWPORT_MARGIN_REMS: f32 = 0.75;
const ROW_HEIGHT_REMS: f32 = 30. / 16.;
const TOKEN_SIZE_REMS: f32 = 11.5 / 16.;

fn keep_editor_focus(window: &mut Window, cx: &mut App) {
    // EXTERNAL(gpui): prevent_default stops mouse-down from blurring the editor so it can receive Enter.
    window.prevent_default();
    cx.stop_propagation();
}

pub(crate) fn render(
    menu: &Entity<SlashMenu>,
    editor: &Entity<EditorState>,
    font: SharedString,
    text_size: Pixels,
    cx: &App,
) -> Option<AnyElement> {
    let (start, items, selected) = menu.read(cx).shown(editor.entity_id())?;
    let menu = menu.clone();
    let build = move |stacked: bool, cx: &App| {
        let theme = cx.theme();
        let label_size = chrome::label_size();
        let status_size = chrome::status_size();
        let token_size = rems(TOKEN_SIZE_REMS);
        let row_height = rems(ROW_HEIGHT_REMS);

        let mut rows: Vec<AnyElement> = Vec::with_capacity(items.len() + 1);
        let mut prev_group: Option<u8> = None;
        for (ix, item) in items.iter().enumerate() {
            let group = item.command_kind.group();
            if prev_group.is_some_and(|prev| prev != group) {
                rows.push(
                    div()
                        .h_px()
                        .mx_2()
                        .my_1()
                        .bg(theme.border)
                        .into_any_element(),
                );
            }
            prev_group = Some(group);

            let is_selected = ix == selected;
            let menu = menu.clone();
            let icon_color = if is_selected {
                theme.foreground
            } else {
                theme.muted_foreground
            };
            let token_color = if is_selected {
                theme.foreground.opacity(0.75)
            } else {
                theme.muted_foreground
            };
            let highlight = (item.matched > 1).then(|| {
                let style = HighlightStyle {
                    color: Some(theme.primary),
                    font_weight: Some(FontWeight::SEMIBOLD),
                    ..Default::default()
                };
                (0..item.matched, style)
            });

            rows.push(
                div()
                    .id(ix)
                    .h(row_height)
                    .px_2p5()
                    .rounded(theme.radius)
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .gap_2p5()
                    .whitespace_nowrap()
                    .map(|row| {
                        if is_selected {
                            row.bg(theme.list_active).text_color(theme.foreground)
                        } else {
                            row.text_color(theme.foreground)
                                .hover(|row| row.bg(theme.list_hover))
                        }
                    })
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        keep_editor_focus(window, cx);
                        menu.update(cx, |menu, _| menu.select(ix));
                        let enter = Enter {
                            secondary: false,
                            shift: false,
                        };
                        window.dispatch_action(Box::new(enter), cx);
                    })
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .w_4()
                            .text_color(icon_color)
                            .child(Icon::new(item.command_kind.icon()).small()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(label_size)
                            .when(is_selected, |this| this.font_weight(FontWeight::MEDIUM))
                            .child(item.command_kind.title()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .max_w(rems(8.5))
                            .overflow_hidden()
                            .text_ellipsis()
                            .font_family(theme.mono_font_family.clone())
                            .text_size(token_size)
                            .text_color(token_color)
                            .child(StyledText::new(item.label.clone()).with_highlights(highlight)),
                    )
                    .into_any_element(),
            );
        }

        let footer = chrome::picker_footer(cx)
            .min_h_8()
            .px_2p5()
            .py_1()
            .rounded_b(theme.radius_lg)
            .child(chrome::picker_shortcut_hint("enter", "Insert", cx))
            .child(chrome::picker_shortcut_hint("tab", "Complete", cx));

        let list = div()
            .bg(theme.popover)
            .text_color(theme.popover_foreground)
            .shadow(chrome::floating_surface_shadow(cx))
            .rounded(theme.radius_lg)
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                keep_editor_focus(window, cx);
            })
            .w(rems(LIST_WIDTH_REMS))
            .flex()
            .flex_col()
            .child(div().p_1p5().flex().flex_col().gap_0p5().children(rows))
            .child(footer);

        let item = &items[selected];
        let preview = div()
            .bg(theme.popover)
            .text_color(theme.popover_foreground)
            .shadow(chrome::floating_surface_shadow(cx))
            .rounded(theme.radius_lg)
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                keep_editor_focus(window, cx);
            })
            .min_w(rems(PREVIEW_MIN_WIDTH_REMS))
            .max_w(rems(PREVIEW_MAX_WIDTH_REMS))
            .when(stacked, |this| this.w(rems(LIST_WIDTH_REMS)))
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .text_size(status_size)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.foreground)
                    .child(
                        Icon::new(item.command_kind.icon())
                            .xsmall()
                            .flex_none()
                            .text_color(theme.muted_foreground),
                    )
                    .child(div().min_w_0().truncate().child(item.detail.clone())),
            )
            .child(
                div()
                    .bg(chrome::picker_footer_bg(cx))
                    .border_1()
                    .border_color(theme.border)
                    .rounded(theme.radius)
                    .px_2p5()
                    .py_2()
                    .overflow_hidden()
                    .font_family(theme.mono_font_family.clone())
                    .text_size(status_size)
                    .line_height(relative(1.5))
                    .text_color(theme.foreground.opacity(0.88))
                    .children(item.preview.lines().map(|line| {
                        div()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(if line.is_empty() {
                                SharedString::new_static(" ")
                            } else {
                                SharedString::from(line.to_string())
                            })
                    })),
            )
            .when_some(item.hint, |preview, hint| {
                preview.child(
                    div()
                        .text_size(status_size)
                        .line_height(relative(1.4))
                        .text_color(theme.muted_foreground)
                        .child(hint_text(hint, theme.foreground)),
                )
            });

        div()
            .font_family(theme.font_family.clone())
            .flex()
            .when(stacked, |this| this.flex_col())
            .items_start()
            .gap(rems(MENU_GAP_REMS))
            .text_color(theme.popover_foreground)
            .child(list)
            .child(preview)
            .into_any_element()
    };
    let popup = CaretPopup {
        editor: editor.downgrade(),
        start,
        font,
        text_size,
        build: Box::new(build),
        content: None,
    };
    // EXTERNAL(gpui): Wrapped in `deferred(...)` so prepaint runs after `EditorState` records its caret geometry for the current frame.
    Some(deferred(popup).with_priority(1).into_any_element())
}

fn hint_text(hint: &str, example: gpui_kit::Hsla) -> StyledText {
    let mut text = String::new();
    let mut highlights = Vec::new();
    for (ix, part) in hint.split('`').enumerate() {
        if ix % 2 == 1 {
            let style = HighlightStyle {
                color: Some(example),
                font_weight: Some(FontWeight::MEDIUM),
                ..Default::default()
            };
            highlights.push((text.len()..text.len() + part.len(), style));
        }
        text.push_str(part);
    }
    StyledText::new(text).with_highlights(highlights)
}

type BuildMenu = Box<dyn Fn(bool, &App) -> AnyElement>;

struct CaretAnchor {
    left: Pixels,
    top: Pixels,
    bottom: Pixels,
}

struct CaretPopup {
    editor: WeakEntity<EditorState>,
    start: usize,
    font: SharedString,
    text_size: Pixels,
    build: BuildMenu,
    content: Option<AnyElement>,
}

impl CaretPopup {
    fn anchor(&self, editor: &EditorState, window: &mut Window) -> Option<CaretAnchor> {
        let geometry = editor.prepaint_caret_geometry()?;
        let caret = geometry.cursor_bounds();
        let top = caret.origin.y + geometry.scroll_offset().y;
        let cursor = editor.cursor();
        let typed = if self.start <= cursor {
            editor.text().slice(self.start..cursor).to_string()
        } else {
            String::new()
        };
        let run = TextRun {
            len: typed.len(),
            font: gpui_kit::font(self.font.clone()),
            color: gpui_kit::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let typed_width = window
            .text_system()
            .shape_line(typed.into(), self.text_size, &[run], None)
            .width;
        let left = (caret.origin.x - typed_width).max(geometry.input_bounds().origin.x);
        Some(CaretAnchor {
            left,
            top,
            bottom: top + geometry.line_height(),
        })
    }
}

impl Element for CaretPopup {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (window.request_layout(Style::default(), [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(editor) = self.editor.upgrade() else {
            return;
        };
        let Some(anchor) = self.anchor(editor.read(cx), window) else {
            return;
        };
        let viewport = window.viewport_size();
        let rem = window.rem_size();
        let (gap, margin) = (rem * MENU_GAP_REMS, rem * VIEWPORT_MARGIN_REMS);
        let side_by_side = rem * (LIST_WIDTH_REMS + MENU_GAP_REMS + PREVIEW_MAX_WIDTH_REMS);
        let stacked = side_by_side + margin * 2. > viewport.width;
        let mut content = (self.build)(stacked, cx);
        let size: Size<Pixels> = content.layout_as_root(
            Size {
                width: AvailableSpace::MinContent,
                height: AvailableSpace::MinContent,
            },
            window,
            cx,
        );
        let x = anchor
            .left
            .min(viewport.width - margin - size.width)
            .max(margin);
        let below = anchor.bottom + gap;
        let y = if below + size.height + margin <= viewport.height {
            below
        } else {
            anchor.top - gap - size.height
        };
        let y = y.min(viewport.height - margin - size.height).max(margin);
        content.prepaint_at(point(x, y), window, cx);
        self.content = Some(content);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(content) = self.content.as_mut() {
            content.paint(window, cx);
        }
    }
}

impl IntoElement for CaretPopup {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}
