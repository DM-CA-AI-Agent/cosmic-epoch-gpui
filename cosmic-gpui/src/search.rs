// SPDX-License-Identifier: MPL-2.0

use gpui::{
    Context, EventEmitter, FocusHandle, Focusable, IntoElement, KeyDownEvent, Render, SharedString,
    Window, div, prelude::*, px,
};

use crate::theme::{CosmicTheme, radius, rgba};

/// Emitted whenever the text of a [`SearchInput`] changes.
pub struct SearchChanged(pub String);

/// A single-line search box. Text is typed at the end only: there is no cursor
/// movement, selection, clipboard or input method support yet.
pub struct SearchInput {
    focus: FocusHandle,
    placeholder: SharedString,
    text: String,
}

impl EventEmitter<SearchChanged> for SearchInput {}

impl Focusable for SearchInput {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl SearchInput {
    pub fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            placeholder: placeholder.into(),
            text: String::new(),
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.text.clear();
        cx.emit(SearchChanged(String::new()));
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let command = key.modifiers.control || key.modifiers.platform;
        if edit(&mut self.text, &key.key, key.key_char.as_deref(), command) {
            cx.emit(SearchChanged(self.text.clone()));
            cx.notify();
            cx.stop_propagation();
        }
    }
}

/// Applies one key press to `text`, returning whether it changed.
fn edit(text: &mut String, key: &str, typed: Option<&str>, command: bool) -> bool {
    match key {
        "backspace" => text.pop().is_some(),
        "escape" if !text.is_empty() => {
            text.clear();
            true
        }
        _ => match typed {
            Some(typed) if !command && !typed.chars().any(char::is_control) => {
                text.push_str(typed);
                !typed.is_empty()
            }
            _ => false,
        },
    }
}

impl Render for SearchInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = CosmicTheme::get(cx);
        let layer = theme.primary(false);
        let border = if self.focus.is_focused(window) {
            rgba(theme.accent_color())
        } else {
            rgba(layer.divider)
        };
        let empty = self.text.is_empty();
        let shown: SharedString = if empty {
            self.placeholder.clone()
        } else {
            self.text.clone().into()
        };
        div()
            .id("search")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .on_click(cx.listener(|this, _, window, cx| window.focus(&this.focus, cx)))
            .w(px(360.0))
            .px_4()
            .py_1()
            .rounded(radius(theme.radius_xl()))
            .border_2()
            .border_color(border)
            .bg(rgba(layer.base))
            .cursor_text()
            .truncate()
            .when(empty, |d| d.opacity(0.6))
            .child(shown)
    }
}

#[cfg(test)]
mod tests {
    use super::edit;

    #[test]
    fn typing_appends_and_backspace_removes() {
        let mut text = String::new();
        assert!(edit(&mut text, "a", Some("a"), false));
        assert!(edit(&mut text, "b", Some("b"), false));
        assert!(edit(&mut text, "backspace", None, false));
        assert_eq!(text, "a");
    }

    #[test]
    fn shortcuts_and_control_keys_do_not_type() {
        let mut text = String::new();
        assert!(!edit(&mut text, "c", Some("c"), true));
        assert!(!edit(&mut text, "enter", Some("\n"), false));
        assert!(!edit(&mut text, "backspace", None, false));
        assert!(text.is_empty());
    }

    #[test]
    fn escape_clears() {
        let mut text = String::from("abc");
        assert!(edit(&mut text, "escape", None, false));
        assert!(text.is_empty());
    }
}
