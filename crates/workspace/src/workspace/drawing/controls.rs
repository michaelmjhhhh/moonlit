use super::*;
use board::{FillStyle, Property, StrokeStyle};
use gpui_kit::{WeakEntity, component::menu::PopupMenu};

type View = WeakEntity<BoardView>;
fn item(
    view: &View,
    label: &'static str,
    enabled: bool,
    run: impl Fn(&mut BoardView, &mut Window, &mut Context<BoardView>) + 'static,
) -> PopupMenuItem {
    let view = view.clone();
    PopupMenuItem::new(label)
        .disabled(!enabled)
        .on_click(move |_, window, cx| {
            view.update(cx, |v, cx| {
                v.focus.focus(window, cx);
                run(v, window, cx)
            })
            .ok();
        })
}
fn op(view: &View, label: &'static str, enabled: bool, action: Edit) -> PopupMenuItem {
    item(view, label, enabled, move |v, _, cx| v.run(action, cx))
}
pub(super) fn menu(
    menu: PopupMenu,
    view: View,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let Some(entity) = view.upgrade() else {
        return menu;
    };
    let v = entity.read(cx);
    let n = v.selected.len();
    let can = v.editable();
    let sel = can && n > 0;
    let available = |op| can && v.drawing.can_edit(&v.selected, op);
    let focus = v.focus.clone();
    let order = view.clone();
    let align = view.clone();
    let style = view.clone();
    let frame = available(Edit::SelectFrameContents);
    let paste = sel && v.copied_style.is_some();
    let (snap, grid) = (v.snap, v.drawing.grid);
    menu.item(item(&view, "Copy", sel, |v, _, cx| v.copy(false, cx)))
        .item(item(&view, "Cut", sel, |v, _, cx| v.copy(true, cx)))
        .item(item(&view, "Paste", can, BoardView::paste))
        .item(op(&view, "Duplicate", sel, Edit::Duplicate))
        .item(item(&view, "Delete", sel, |v, _, cx| v.delete(cx)))
        .separator()
        .item(op(&view, "Group", available(Edit::Group), Edit::Group))
        .item(op(
            &view,
            "Ungroup",
            available(Edit::Ungroup),
            Edit::Ungroup,
        ))
        .item(op(&view, "Lock", sel, Edit::Lock))
        .item(op(
            &view,
            "Unlock all",
            available(Edit::UnlockAll),
            Edit::UnlockAll,
        ))
        .item(op(
            &view,
            "Toggle curve",
            available(Edit::Curve),
            Edit::Curve,
        ))
        .submenu("Edit selection", window, cx, move |menu, _, _| {
            menu.item(item(&style, "Copy styles", sel, |v, _, cx| {
                v.copy_style(cx)
            }))
            .item(item(&style, "Paste styles", paste, |v, _, cx| {
                v.paste_style(cx)
            }))
            .item(op(&style, "Flip horizontally", sel, Edit::FlipH))
            .item(op(&style, "Flip vertically", sel, Edit::FlipV))
            .item(item(&style, "Wrap or unwrap", sel, |v, _, cx| {
                v.toggle_wrap(cx)
            }))
            .item(op(
                &style,
                "Select frame contents",
                frame,
                Edit::SelectFrameContents,
            ))
            .item(op(
                &style,
                "Remove from frame",
                frame,
                Edit::RemoveFrameContents,
            ))
        })
        .submenu("Arrange", window, cx, move |menu, _, _| {
            [
                ("Bring to front", Edit::Front),
                ("Bring forward", Edit::Forward),
                ("Send backward", Edit::Backward),
                ("Send to back", Edit::Back),
            ]
            .into_iter()
            .fold(menu, |m, (label, action)| {
                m.item(op(&order, label, sel, action))
            })
        })
        .submenu("Align and distribute", window, cx, move |menu, _, _| {
            [
                ("Align left", Edit::Left),
                ("Center horizontally", Edit::Center),
                ("Align right", Edit::Right),
                ("Align top", Edit::Top),
                ("Center vertically", Edit::Middle),
                ("Align bottom", Edit::Bottom),
                ("Distribute horizontally", Edit::DistributeX),
                ("Distribute vertically", Edit::DistributeY),
            ]
            .into_iter()
            .fold(menu, |m, (label, action)| {
                let count = if matches!(action, Edit::DistributeX | Edit::DistributeY) {
                    3
                } else {
                    2
                };
                m.item(op(&align, label, sel && n >= count, action))
            })
        })
        .separator()
        .item(item(
            &view,
            if snap {
                "Disable snapping"
            } else {
                "Snap to objects"
            },
            can,
            |v, _, cx| v.toggle_snap(cx),
        ))
        .item(item(
            &view,
            if grid { "Hide grid" } else { "Show grid" },
            can,
            |v, _, cx| v.toggle_grid(cx),
        ))
        .separator()
        .submenu("Export", window, cx, move |menu, _, _| {
            menu.action_context(focus.clone())
                .item(item(&view, "PNG…", true, |v, w, cx| {
                    v.export(false, w, cx)
                }))
                .item(item(&view, "SVG…", true, |v, w, cx| {
                    v.export(true, w, cx)
                }))
                .separator()
                .menu("HTML…", Box::new(ExportHtml))
                .menu("PDF…", Box::new(ExportPdf))
                .menu("Word Document…", Box::new(ExportDocx))
        })
}

impl BoardView {
    fn property(&mut self, p: &Property, cx: &mut Context<Self>) {
        self.style.set(p);
        if !self.selected.is_empty() {
            let ids = self.selected.clone();
            self.change(cx, |d| {
                d.style(&ids, p);
                ids
            });
        }
        cx.notify();
    }
    pub(super) fn style_panel(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let active_fg = theme.foreground;
        let track_bg = if theme.is_dark() {
            theme.background
        } else {
            theme.tab_bar_segmented
        };
        let segment_active_bg = if theme.is_dark() {
            theme.accent
        } else {
            theme.background
        };
        let segment_radius = (theme.radius - window.rem_size() * 0.125).max(Pixels::ZERO);
        let style = self
            .drawing
            .style_for(&self.selected)
            .unwrap_or_else(|| self.style.clone());
        let label = |name: &'static str| {
            div()
                .text_size(crate::chrome::status_size())
                .font_weight(gpui_kit::FontWeight::MEDIUM)
                .text_color(muted)
                .child(name)
        };
        let row = || div().flex().items_center().gap_1();
        let choices = |name: &'static str, values: Vec<(&'static str, Property)>| {
            div().flex().flex_col().gap_1p5().child(label(name)).child(
                div()
                    .flex()
                    .items_center()
                    .gap_0p5()
                    .p_0p5()
                    .rounded(theme.radius)
                    .bg(track_bg)
                    .children(values.into_iter().map(|(text, p)| {
                        let selected = style.matches(&p);
                        Button::new(SharedString::from(format!("{name}-{text}")))
                            .ghost()
                            .xsmall()
                            .flex_1()
                            .rounded(segment_radius)
                            .label(text)
                            .selected(selected)
                            .toggled(selected)
                            .when(!selected, |b| b.text_color(muted))
                            .when(selected, |b| {
                                b.bg(segment_active_bg)
                                    .text_color(active_fg)
                                    .shadow(crate::chrome::segment_shadow(cx))
                            })
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.focus.focus(w, cx);
                                v.property(&p, cx)
                            }))
                    })),
            )
        };
        let colors = |fill: bool| {
            let palette = if fill { board::FILLS } else { board::INKS };
            row().children(palette.into_iter().map(|c| {
                let p = if fill {
                    Property::Background(c.into())
                } else {
                    Property::Stroke(c.into())
                };
                let color = gpui_kit::Rgba::try_from(c).ok();
                div()
                    .id(c)
                    .size_7()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(if style.matches(&p) {
                        theme.primary
                    } else {
                        theme.border
                    })
                    .p_0p5()
                    .cursor_pointer()
                    .hover(|s| s.border_color(theme.primary))
                    .child(
                        div()
                            .size_full()
                            .flex()
                            .justify_center()
                            .items_center()
                            .rounded(theme.radius)
                            .when_some(color, |el, c| el.bg(c))
                            .when(color.is_none(), |el| el.child("∕")),
                    )
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.focus.focus(w, cx);
                        v.property(&p, cx)
                    }))
            }))
        };
        div()
            .occlude()
            .absolute()
            .id("drawing-styles")
            .top(gpui_kit::relative(1.))
            .mt_4()
            .right_3()
            .max_h(px((self.size()[1] as f32 - 140.).max(80.)))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_2p5()
            .p_3()
            .rounded(theme.radius_lg)
            .bg(theme.popover)
            .text_color(theme.foreground)
            .text_xs()
            .shadow(crate::chrome::floating_surface_shadow(cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .child(label("Stroke"))
                    .child(colors(false)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .child(label("Background"))
                    .child(colors(true)),
            )
            .child(div().h_px().bg(theme.border))
            .child(choices(
                "Fill",
                vec![
                    ("Solid", Property::Fill(FillStyle::Solid)),
                    ("Hatch", Property::Fill(FillStyle::Hachure)),
                    ("Cross", Property::Fill(FillStyle::CrossHatch)),
                ],
            ))
            .child(choices(
                "Width",
                vec![
                    ("Thin", Property::Width(1.)),
                    ("Medium", Property::Width(2.)),
                    ("Bold", Property::Width(4.)),
                ],
            ))
            .child(choices(
                "Stroke style",
                vec![
                    ("Line", Property::Pattern(StrokeStyle::Solid)),
                    ("Dash", Property::Pattern(StrokeStyle::Dashed)),
                    ("Dot", Property::Pattern(StrokeStyle::Dotted)),
                ],
            ))
            .child(choices(
                "Opacity",
                vec![
                    ("25%", Property::Opacity(25.)),
                    ("50%", Property::Opacity(50.)),
                    ("75%", Property::Opacity(75.)),
                    ("100%", Property::Opacity(100.)),
                ],
            ))
    }
}
