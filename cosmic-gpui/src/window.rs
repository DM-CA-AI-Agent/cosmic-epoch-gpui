// SPDX-License-Identifier: MPL-2.0

//! What an application window is made of: a header bar with window buttons,
//! edges to resize by, and menus.

use gpui::{
    Action, AnyElement, App, Context, CursorStyle, Decorations, Div, ElementId, Entity,
    FocusHandle, IntoElement, MouseButton, Pixels, Point, ResizeEdge, SharedString, Stateful,
    Window, anchored, deferred, div, prelude::*, px,
};

use crate::{CosmicTheme, icon, lookup_icon, radius, rgba};

const HEADER_HEIGHT: f32 = 44.0;
const EDGE: f32 = 6.0;
const CORNER: f32 = 12.0;

/// An icon from the theme, or `fallback` as text where the theme lacks it.
pub fn symbol(name: &str, fallback: &'static str, color: gpui::Rgba) -> AnyElement {
    match lookup_icon(name) {
        Some(path) => icon(path, px(16.0), color),
        None => div()
            .min_w(px(16.0))
            .text_center()
            .child(fallback)
            .into_any_element(),
    }
}

/// A square button showing an icon, for header bars and toolbars.
pub fn icon_button(
    id: impl Into<ElementId>,
    name: &str,
    fallback: &'static str,
    cx: &App,
) -> Stateful<Div> {
    let theme = CosmicTheme::get(cx);
    let colors = &theme.text_button;
    let (hover, pressed) = (rgba(colors.hover), rgba(colors.pressed));
    let ring = rgba(theme.accent_color());
    div()
        .id(id)
        .tab_index(0)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(32.0))
        .rounded(radius(theme.radius_xl()))
        .border_2()
        .border_color(rgba(colors.base))
        .focus_visible(move |s| s.border_color(ring))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .active(move |s| s.bg(pressed))
        .child(symbol(name, fallback, rgba(colors.on)))
}

/// The bar across the top of a window: `start` on the left, the title in the
/// middle, `end` and the window buttons on the right.
pub fn header_bar(
    title: impl Into<SharedString>,
    start: impl IntoElement,
    end: impl IntoElement,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    let theme = CosmicTheme::get(cx);
    let on = rgba(theme.background(false).on);
    let controls = window.window_controls();
    // With server decorations the compositor draws the window buttons.
    let buttons = matches!(window.window_decorations(), Decorations::Client { .. }).then(|| {
        div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .when(controls.minimize, |row| {
                row.child(
                    icon_button("window-minimize", "window-minimize-symbolic", "–", cx)
                        .on_click(|_, window, _| window.minimize_window()),
                )
            })
            .when(controls.maximize, |row| {
                let name = if window.is_maximized() {
                    "window-restore-symbolic"
                } else {
                    "window-maximize-symbolic"
                };
                row.child(
                    icon_button("window-maximize", name, "□", cx)
                        .on_click(|_, window, _| window.zoom_window()),
                )
            })
            .child(
                icon_button("window-close", "window-close-symbolic", "×", cx)
                    .on_click(|_, window, _| window.remove_window()),
            )
    });
    let side = || div().flex().flex_1().items_center().gap(px(4.0));
    // Buttons take the press themselves, so only bare bar moves the window.
    let keep = |row: Div| row.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    div()
        .id("header-bar")
        .flex()
        .flex_none()
        .items_center()
        .h(px(HEADER_HEIGHT))
        .px(px(8.0))
        .gap(px(8.0))
        .text_color(on)
        .on_mouse_down(MouseButton::Left, |event, window, _| {
            if event.click_count == 2 {
                window.zoom_window();
            } else {
                window.start_window_move();
            }
        })
        .on_mouse_down(MouseButton::Right, |event, window, _| {
            window.show_window_menu(event.position)
        })
        .child(side().child(keep(div().flex().items_center().child(start))))
        .child(crate::heading(title).min_w_0().truncate())
        .child(
            side().justify_end().child(keep(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(end)
                    .children(buttons),
            )),
        )
}

/// The root of an application window.
pub fn window_frame(cx: &App) -> Div {
    let theme = CosmicTheme::get(cx);
    div()
        .size_full()
        .relative()
        .flex()
        .flex_col()
        .font_family(CosmicTheme::font_family(cx))
        .text_size(px(14.0))
        .bg(rgba(theme.background(false).base))
        .text_color(rgba(theme.background(false).on))
}

/// The resize edges. Add them last to a [`window_frame`], so they are on top.
pub fn resize_edges(window: &Window) -> Vec<AnyElement> {
    let Decorations::Client { tiling } = window.window_decorations() else {
        return Vec::new();
    };
    if window.is_maximized() || window.is_fullscreen() {
        return Vec::new();
    }
    use ResizeEdge::*;
    let edges = [
        (Top, !tiling.top, CursorStyle::ResizeUpDown),
        (Bottom, !tiling.bottom, CursorStyle::ResizeUpDown),
        (Left, !tiling.left, CursorStyle::ResizeLeftRight),
        (Right, !tiling.right, CursorStyle::ResizeLeftRight),
        (
            TopLeft,
            !tiling.top && !tiling.left,
            CursorStyle::ResizeUpLeftDownRight,
        ),
        (
            BottomRight,
            !tiling.bottom && !tiling.right,
            CursorStyle::ResizeUpLeftDownRight,
        ),
        (
            TopRight,
            !tiling.top && !tiling.right,
            CursorStyle::ResizeUpRightDownLeft,
        ),
        (
            BottomLeft,
            !tiling.bottom && !tiling.left,
            CursorStyle::ResizeUpRightDownLeft,
        ),
    ];
    edges
        .into_iter()
        .enumerate()
        .filter(|(_, (_, free, _))| *free)
        .map(|(index, (edge, _, cursor))| {
            let area = div()
                .id(("resize-edge", index))
                .absolute()
                .cursor(cursor)
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    window.start_window_resize(edge);
                });
            match edge {
                Top => area.top_0().left_0().right_0().h(px(EDGE)),
                Bottom => area.bottom_0().left_0().right_0().h(px(EDGE)),
                Left => area.left_0().top_0().bottom_0().w(px(EDGE)),
                Right => area.right_0().top_0().bottom_0().w(px(EDGE)),
                TopLeft => area.top_0().left_0().size(px(CORNER)),
                TopRight => area.top_0().right_0().size(px(CORNER)),
                BottomLeft => area.bottom_0().left_0().size(px(CORNER)),
                BottomRight => area.bottom_0().right_0().size(px(CORNER)),
            }
            .into_any_element()
        })
        .collect()
}

/// A line of a menu.
pub enum MenuEntry {
    /// Does `action`. A check mark is kept beside it when `checked`.
    Action {
        label: SharedString,
        action: Box<dyn Action>,
        checked: bool,
    },
    Submenu {
        label: SharedString,
        entries: Vec<MenuEntry>,
    },
    Divider,
}

impl MenuEntry {
    pub fn new(label: impl Into<SharedString>, action: impl Action) -> Self {
        Self::Action {
            label: label.into(),
            action: Box::new(action),
            checked: false,
        }
    }

    pub fn checked(mut self, on: bool) -> Self {
        if let Self::Action { checked, .. } = &mut self {
            *checked = on;
        }
        self
    }

    pub fn submenu(label: impl Into<SharedString>, entries: Vec<MenuEntry>) -> Self {
        Self::Submenu {
            label: label.into(),
            entries,
        }
    }
}

/// Which menu of a window is open. A window keeps one in an entity and redraws
/// when it changes.
#[derive(Default)]
pub struct MenuState {
    open: Option<Open>,
}

struct Open {
    /// The menu of the bar, or `None` for a menu opened at a point.
    bar: Option<usize>,
    position: Option<Point<Pixels>>,
    submenu: Option<usize>,
    /// Where the focus was, so the action reaches what the user was using.
    focus: Option<FocusHandle>,
}

impl MenuState {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    fn open(
        &mut self,
        bar: Option<usize>,
        position: Option<Point<Pixels>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let focus = match self.open.take() {
            Some(open) => open.focus,
            None => window.focused(cx),
        };
        self.open = Some(Open {
            bar,
            position,
            submenu: None,
            focus,
        });
        cx.notify();
    }

    /// Opens a context menu where the pointer is.
    pub fn open_at(&mut self, position: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        self.open(None, Some(position), window, cx);
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.open.take().is_some() {
            cx.notify();
        }
    }
}

/// The names of the menus in a row, with the open one hanging under its name.
pub fn menu_bar(
    state: &Entity<MenuState>,
    menus: Vec<(SharedString, Vec<MenuEntry>)>,
    window: &Window,
    cx: &App,
) -> Div {
    let theme = CosmicTheme::get(cx);
    let hover = rgba(theme.text_button.hover);
    let corner = radius(theme.radius_s());
    let open_bar = state.read(cx).open.as_ref().and_then(|open| open.bar);
    div()
        .flex()
        .items_center()
        .children(
            menus
                .into_iter()
                .enumerate()
                .map(|(index, (label, entries))| {
                    let is_open = open_bar == Some(index);
                    let click = state.clone();
                    let slide = state.clone();
                    div()
                        .relative()
                        .child(
                            div()
                                .id(("menu", index))
                                .tab_index(0)
                                .px(px(8.0))
                                .py(px(4.0))
                                .rounded(corner)
                                .cursor_pointer()
                                .when(is_open, |name| name.bg(hover))
                                .hover(move |s| s.bg(hover))
                                .on_click(move |_, window, cx| {
                                    click.update(cx, |state, cx| {
                                        if state.open.as_ref().is_some_and(|o| o.bar == Some(index))
                                        {
                                            state.close(cx);
                                        } else {
                                            state.open(Some(index), None, window, cx);
                                        }
                                    })
                                })
                                // With one menu open, pointing at another name opens that one.
                                .on_hover(move |hovered, window, cx| {
                                    slide.update(cx, |state, cx| {
                                        let other = state
                                            .open
                                            .as_ref()
                                            .is_some_and(|o| o.bar.is_some_and(|bar| bar != index));
                                        if *hovered && other {
                                            state.open(Some(index), None, window, cx);
                                        }
                                    })
                                })
                                .child(label),
                        )
                        .when(is_open, |menu| {
                            menu.child(deferred(
                                div().absolute().top_full().left_0().child(
                                    anchored()
                                        .snap_to_window_with_margin(px(8.0))
                                        .child(menu_panel(state, entries, window, cx)),
                                ),
                            ))
                        })
                }),
        )
}

/// The open context menu, if [`MenuState::open_at`] asked for one.
pub fn context_menu(
    state: &Entity<MenuState>,
    entries: Vec<MenuEntry>,
    window: &Window,
    cx: &App,
) -> Option<AnyElement> {
    let open = state.read(cx).open.as_ref()?;
    let position = open.position?;
    Some(
        deferred(
            anchored()
                .position(position)
                .snap_to_window_with_margin(px(8.0))
                .child(menu_panel(state, entries, window, cx)),
        )
        .into_any_element(),
    )
}

fn panel(cx: &App) -> Div {
    let theme = CosmicTheme::get(cx);
    let component = &theme.background(false).component;
    div()
        .flex()
        .flex_col()
        .w(px(300.0))
        .py(px(4.0))
        .rounded(radius(theme.radius_s()))
        .border_1()
        .border_color(rgba(component.divider))
        .bg(rgba(component.base))
        .text_color(rgba(component.on))
}

fn menu_panel(
    state: &Entity<MenuState>,
    entries: Vec<MenuEntry>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let outside = state.clone();
    panel(cx)
        .occlude()
        .on_mouse_down_out(move |_, _, cx| {
            // Later, so a press on the bar still sees the menu open and closes it.
            let outside = outside.clone();
            cx.defer(move |cx| outside.update(cx, |state, cx| state.close(cx)));
        })
        .children(rows(state, entries, false, window, cx))
        .into_any_element()
}

fn rows(
    state: &Entity<MenuState>,
    entries: Vec<MenuEntry>,
    nested: bool,
    window: &Window,
    cx: &App,
) -> Vec<AnyElement> {
    let theme = CosmicTheme::get(cx);
    let component = &theme.background(false).component;
    let (hover, divider, on) = (
        rgba(component.hover),
        rgba(component.divider),
        rgba(component.on),
    );
    let dim = gpui::Rgba { a: 0.6, ..on };
    let (submenu, focus) = match &state.read(cx).open {
        Some(open) => (open.submenu, open.focus.clone()),
        None => (None, None),
    };
    let level = usize::from(nested);
    let row = |index: usize| {
        div()
            .id(("menu-row", index * 2 + level))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .h(px(32.0))
            .px(px(12.0))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
    };
    entries
        .into_iter()
        .enumerate()
        .map(|(index, entry)| match entry {
            MenuEntry::Divider => div().h(px(1.0)).my(px(4.0)).bg(divider).into_any_element(),
            MenuEntry::Action {
                label,
                action,
                checked,
            } => {
                let keys = match &focus {
                    Some(focus) => window.bindings_for_action_in(action.as_ref(), focus),
                    None => window.bindings_for_action(action.as_ref()),
                };
                let shortcut = keys.last().map(|binding| {
                    binding
                        .keystrokes()
                        .iter()
                        .map(|keystroke| keystroke.unparse(gpui::OperatingSystem::Linux))
                        .collect::<Vec<_>>()
                        .join(" ")
                });
                let close = state.clone();
                let focus = focus.clone();
                let point = state.clone();
                row(index)
                    // Pointing at an ordinary row puts a submenu away.
                    .on_hover(move |hovered, _, cx| {
                        if *hovered && !nested {
                            point.update(cx, |state, cx| {
                                if let Some(open) = &mut state.open
                                    && open.submenu.take().is_some()
                                {
                                    cx.notify();
                                }
                            })
                        }
                    })
                    .on_click(move |_, window, cx| {
                        close.update(cx, |state, cx| state.close(cx));
                        if let Some(focus) = &focus {
                            window.focus(focus, cx);
                        }
                        window.dispatch_action(action.boxed_clone(), cx);
                    })
                    .child(div().w(px(16.0)).flex_none().when(checked, |mark| {
                        mark.child(symbol("object-select-symbolic", "✓", on))
                    }))
                    .child(div().flex_1().min_w_0().truncate().child(label))
                    .children(shortcut.map(|keys| div().text_color(dim).child(keys)))
                    .into_any_element()
            }
            MenuEntry::Submenu { label, entries } => {
                let is_open = submenu == Some(index) && !entries.is_empty();
                let point = state.clone();
                let empty = entries.is_empty();
                let child = is_open.then(|| {
                    deferred(
                        div().absolute().top_0().left_full().child(
                            anchored().snap_to_window_with_margin(px(8.0)).child(
                                panel(cx)
                                    .occlude()
                                    .children(rows(state, entries, true, window, cx)),
                            ),
                        ),
                    )
                    .with_priority(1)
                });
                div()
                    .relative()
                    .child(
                        row(index)
                            .when(empty, |row| row.text_color(dim))
                            .on_hover(move |hovered, _, cx| {
                                if *hovered {
                                    point.update(cx, |state, cx| {
                                        if let Some(open) = &mut state.open {
                                            open.submenu = Some(index);
                                            cx.notify();
                                        }
                                    })
                                }
                            })
                            .child(div().w(px(16.0)).flex_none())
                            .child(div().flex_1().min_w_0().truncate().child(label))
                            .child(symbol("go-next-symbolic", "›", on)),
                    )
                    .children(child)
                    .into_any_element()
            }
        })
        .collect()
}
