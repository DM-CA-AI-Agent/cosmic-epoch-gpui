// SPDX-License-Identifier: MPL-2.0

//! A button that opens a list to choose one thing from.

use gpui::prelude::*;
use gpui::{
    App, Global, IntoElement, RenderOnce, SharedString, Window, anchored, deferred, div, px,
};

use crate::{Button, ButtonKind, card};

/// The dropdown that is open, if any. One at a time across the window.
#[derive(Default)]
pub struct OpenDropdown(pub Option<SharedString>);

impl Global for OpenDropdown {}

type Select = std::rc::Rc<dyn Fn(usize, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Dropdown {
    id: SharedString,
    labels: Vec<String>,
    selected: Option<usize>,
    on_select: Select,
}

impl Dropdown {
    pub fn new(
        id: impl Into<SharedString>,
        labels: Vec<String>,
        selected: Option<usize>,
        on_select: impl Fn(&usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            labels,
            selected,
            on_select: std::rc::Rc::new(move |index, window, cx| on_select(&index, window, cx)),
        }
    }
}

fn open_dropdown(id: Option<SharedString>, window: &mut Window, cx: &mut App) {
    cx.set_global(OpenDropdown(id));
    window.refresh();
}

impl RenderOnce for Dropdown {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let open = cx
            .try_global::<OpenDropdown>()
            .is_some_and(|open| open.0.as_ref() == Some(&self.id));
        let shown = self
            .selected
            .and_then(|index| self.labels.get(index).cloned())
            .unwrap_or_else(|| "—".to_string());
        let id = self.id.clone();
        let button = Button::new(self.id.clone(), format!("{shown}  ▾"))
            .kind(ButtonKind::Standard)
            .on_click(move |_, window, cx| {
                open_dropdown((!open).then(|| id.clone()), window, cx);
            });
        let menu = open.then(|| {
            let mut list = card(cx)
                .id("dropdown-menu")
                .occlude()
                .flex()
                .flex_col()
                .shadow_lg()
                .max_h(px(320.0))
                .overflow_y_scroll()
                .on_mouse_down_out(|_, window, cx| open_dropdown(None, window, cx));
            for (index, label) in self.labels.into_iter().enumerate() {
                let on_select = self.on_select.clone();
                list = list.child(
                    Button::new(("dropdown-item", index), label)
                        .kind(ButtonKind::Text)
                        .selected(self.selected == Some(index))
                        .on_click(move |_, window, cx| {
                            open_dropdown(None, window, cx);
                            on_select(index, window, cx);
                        }),
                );
            }
            deferred(anchored().snap_to_window_with_margin(px(8.0)).child(list)).with_priority(1)
        });
        div()
            .flex()
            .flex_col()
            .items_end()
            .child(button)
            .children(menu)
    }
}
