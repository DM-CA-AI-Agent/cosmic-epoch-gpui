// SPDX-License-Identifier: MPL-2.0
// The input handling and line painting are adapted from GPUI's `input` example,
// Copyright Zed Industries, licensed under Apache-2.0.

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, ClipboardKind, ContentMask, Context, CursorStyle, Element,
    ElementId, ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle,
    Focusable, GlobalElementId, InspectorElementId, InteractiveElement, IntoElement, KeyBinding,
    LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point,
    Render, ShapedLine, SharedString, Style, TextAlign, TextInputConfiguration, TextRun,
    UTF16Selection, UnderlineStyle, Window, actions, div, fill, point, prelude::*, px, relative,
    size,
};

use crate::buffer::{Buffer, Motion};
use crate::theme::{CosmicTheme, radius, rgba};

actions!(
    cosmic_text_input,
    [
        Backspace,
        Delete,
        BackspaceWord,
        DeleteWord,
        Left,
        Right,
        WordLeft,
        WordRight,
        SelectLeft,
        SelectRight,
        SelectWordLeft,
        SelectWordRight,
        Home,
        End,
        SelectHome,
        SelectEnd,
        SelectAll,
        Copy,
        Cut,
        Paste,
        Submit,
        Escape,
        FocusNext,
        FocusPrevious,
    ]
);

const CONTEXT: &str = "CosmicTextInput";
const FORM: &str = "CosmicForm";

/// Makes Tab and Shift-Tab move between everything focusable in `element`,
/// buttons as well as fields.
pub fn form<E: InteractiveElement>(element: E) -> E {
    element
        .key_context(FORM)
        .on_action(|_: &FocusNext, window, cx| window.focus_next(cx))
        .on_action(|_: &FocusPrevious, window, cx| window.focus_prev(cx))
}

pub(crate) fn bind_keys(cx: &mut App) {
    fn bind<A: gpui::Action>(keys: &'static str, action: A) -> KeyBinding {
        KeyBinding::new(keys, action, Some(CONTEXT))
    }
    cx.bind_keys([
        bind("backspace", Backspace),
        bind("shift-backspace", Backspace),
        bind("delete", Delete),
        bind("ctrl-backspace", BackspaceWord),
        bind("ctrl-delete", DeleteWord),
        bind("left", Left),
        bind("right", Right),
        bind("ctrl-left", WordLeft),
        bind("ctrl-right", WordRight),
        bind("shift-left", SelectLeft),
        bind("shift-right", SelectRight),
        bind("ctrl-shift-left", SelectWordLeft),
        bind("ctrl-shift-right", SelectWordRight),
        bind("home", Home),
        bind("end", End),
        bind("shift-home", SelectHome),
        bind("shift-end", SelectEnd),
        bind("ctrl-a", SelectAll),
        bind("ctrl-c", Copy),
        bind("ctrl-x", Cut),
        bind("ctrl-v", Paste),
        bind("enter", Submit),
        bind("escape", Escape),
    ]);
    cx.bind_keys([
        KeyBinding::new("tab", FocusNext, Some("CosmicTextInput || CosmicForm")),
        KeyBinding::new(
            "shift-tab",
            FocusPrevious,
            Some("CosmicTextInput || CosmicForm"),
        ),
    ]);
}

/// What a [`TextInput`] reports. Read the text with [`TextInput::text`]; it is
/// not copied into events, so that secrets stay in one place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextInputEvent {
    Changed,
    Submitted,
}

/// A single-line text field with a cursor, selection, clipboard and input method
/// support.
pub struct TextInput {
    focus: FocusHandle,
    placeholder: SharedString,
    buffer: Buffer,
    clear_on_escape: bool,
    /// How far the line is shifted left to keep the cursor in view.
    scroll: Pixels,
    last_line: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    selecting: bool,
}

impl EventEmitter<TextInputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TextInput {
    pub fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self::with_buffer(placeholder.into(), Buffer::default(), cx)
    }

    /// A password field. Its text is drawn as bullets, is never put on the
    /// clipboard or handed back to input methods, and is wiped when cleared.
    pub fn password(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self::with_buffer(placeholder.into(), Buffer::secret(), cx)
    }

    fn with_buffer(placeholder: SharedString, buffer: Buffer, cx: &mut Context<Self>) -> Self {
        Self {
            // Tab moves between a form's fields.
            focus: cx.focus_handle().tab_stop(true),
            placeholder,
            buffer,
            clear_on_escape: true,
            scroll: px(0.),
            last_line: None,
            last_bounds: None,
            selecting: false,
        }
    }

    /// Lets Escape reach the parent even when there is text to clear.
    pub fn keep_text_on_escape(mut self) -> Self {
        self.clear_on_escape = false;
        self
    }

    pub fn is_revealed(&self) -> bool {
        self.buffer.is_secret() && !self.buffer.is_masked()
    }

    /// Shows or hides the text of a password field.
    pub fn set_revealed(&mut self, revealed: bool, cx: &mut Context<Self>) {
        self.buffer.set_revealed(revealed);
        cx.notify();
    }

    /// Changes what an empty field says, such as after a change of language.
    pub fn set_placeholder(
        &mut self,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.placeholder = placeholder.into();
        cx.notify();
    }

    pub fn text(&self) -> &str {
        self.buffer.text()
    }

    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.buffer.set_text(text);
        self.changed(cx);
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.buffer.clear();
        self.changed(cx);
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        cx.emit(TextInputEvent::Changed);
        cx.notify();
    }

    fn motion(
        &mut self,
        motion: Motion,
        select: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.buffer.move_cursor(motion, select);
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn delete(&mut self, motion: Motion, window: &mut Window, cx: &mut Context<Self>) {
        if self.buffer.delete(motion) {
            window.notify_text_input_changed(&self.focus);
            self.changed(cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.buffer.copyable() {
            cx.write_clipboard(
                ClipboardKind::Standard,
                ClipboardItem::new_string(text.to_string()),
            );
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if self.buffer.copyable().is_some() {
            self.copy(&Copy, window, cx);
            self.delete(Motion::Left, window, cx);
        }
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx
            .read_clipboard(ClipboardKind::Standard)
            .and_then(|item| item.text())
        {
            self.replace_text_in_range(None, &text, window, cx);
        }
    }

    fn escape(&mut self, _: &Escape, _: &mut Window, cx: &mut Context<Self>) {
        if self.clear_on_escape && !self.buffer.is_empty() {
            self.clear(cx);
        } else {
            cx.propagate();
        }
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        window.request_virtual_keyboard();
        self.selecting = true;
        if event.click_count > 1 {
            self.buffer.select_all();
        } else {
            let offset = self.offset_at(event.position);
            self.buffer.move_to(offset, event.modifiers.shift);
        }
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.selecting {
            let offset = self.offset_at(event.position);
            self.buffer.move_to(offset, true);
            window.notify_text_selection_changed(&self.focus);
            cx.notify();
        }
    }

    fn mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
    }

    fn offset_at(&self, position: Point<Pixels>) -> usize {
        let (Some(bounds), Some(line)) = (self.last_bounds, self.last_line.as_ref()) else {
            return 0;
        };
        if self.buffer.is_empty() {
            return 0;
        }
        let x = position.x - bounds.left() + self.scroll;
        self.buffer.from_display(line.closest_index_for_x(x))
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.buffer.from_utf16(range.start)..self.buffer.from_utf16(range.end)
    }

    fn range_to_utf16(&self, range: Range<usize>) -> Range<usize> {
        self.buffer.to_utf16(range.start)..self.buffer.to_utf16(range.end)
    }
}

impl EntityInputHandler for TextInput {
    fn text_input_configuration(
        &mut self,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> TextInputConfiguration {
        TextInputConfiguration {
            secure: self.buffer.is_secret(),
            ..Default::default()
        }
    }

    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        if self.buffer.is_secret() {
            return None;
        }
        let range = self.range_from_utf16(&range);
        actual.replace(self.range_to_utf16(range.clone()));
        Some(self.buffer.text()[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(self.buffer.selection()),
            reversed: self.buffer.is_reversed(),
        })
    }

    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.range_from_utf16(&range);
        self.buffer.select(range);
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.buffer.to_utf16(self.buffer.text().len()))
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.buffer.marked().map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.buffer.unmark();
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range.map(|range| self.range_from_utf16(&range));
        self.buffer.insert(range, text);
        window.notify_text_input_changed(&self.focus);
        self.changed(cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range.map(|range| self.range_from_utf16(&range));
        self.buffer.compose(range, text, selected);
        window.notify_text_input_changed(&self.focus);
        self.changed(cx);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let line = self.last_line.as_ref()?;
        let range = self.range_from_utf16(&range);
        let x = |offset: usize| {
            if self.buffer.is_empty() {
                bounds.left()
            } else {
                bounds.left() - self.scroll + line.x_for_index(self.buffer.to_display(offset))
            }
        };
        Some(Bounds::from_corners(
            point(x(range.start), bounds.top()),
            point(x(range.end), bounds.bottom()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        self.last_bounds?.localize(&position)?;
        Some(self.buffer.to_utf16(self.offset_at(position)))
    }
}

/// The line of text, with its cursor and selection.
struct Line {
    input: Entity<TextInput>,
}

struct Prepaint {
    line: ShapedLine,
    scroll: Pixels,
    cursor: Option<PaintQuad>,
    selection: Option<PaintQuad>,
}

impl Element for Line {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepaint {
        let input = self.input.read(cx);
        let theme = CosmicTheme::get(cx);
        let accent = rgba(theme.accent_color());
        let style = window.text_style();
        let empty = input.buffer.is_empty();
        let text: SharedString = if empty {
            input.placeholder.clone()
        } else {
            input.buffer.display().into()
        };
        let color = if empty {
            style.color.opacity(0.6)
        } else {
            style.color
        };
        let run = TextRun {
            len: text.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = match input.buffer.marked() {
            Some(marked) => {
                let start = input.buffer.to_display(marked.start);
                let end = input.buffer.to_display(marked.end);
                [
                    TextRun {
                        len: start,
                        ..run.clone()
                    },
                    TextRun {
                        len: end - start,
                        underline: Some(UnderlineStyle {
                            color: Some(color),
                            thickness: px(1.),
                            wavy: false,
                        }),
                        ..run.clone()
                    },
                    TextRun {
                        len: text.len() - end,
                        ..run
                    },
                ]
                .into_iter()
                .filter(|run| run.len > 0)
                .collect()
            }
            None => vec![run],
        };
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(text, font_size, &runs, None);

        let x = |offset: usize| {
            if empty {
                px(0.)
            } else {
                line.x_for_index(input.buffer.to_display(offset))
            }
        };
        let cursor_x = x(input.buffer.cursor());
        let caret = px(2.);
        let width = bounds.size.width;
        let line_end = if empty { px(0.) } else { line.width };
        let scroll = input
            .scroll
            .max(cursor_x + caret - width)
            .min(cursor_x)
            .min((line_end + caret - width).max(px(0.)))
            .max(px(0.));
        let left = bounds.left() - scroll;

        let selected = input.buffer.selection();
        let (selection, cursor) = if selected.is_empty() {
            let cursor = fill(
                Bounds::new(
                    point(left + cursor_x, bounds.top()),
                    size(caret, bounds.size.height),
                ),
                accent,
            );
            (None, Some(cursor))
        } else {
            let mut highlight = accent;
            highlight.a = 0.35;
            let selection = fill(
                Bounds::from_corners(
                    point(left + x(selected.start), bounds.top()),
                    point(left + x(selected.end), bounds.bottom()),
                ),
                highlight,
            );
            (Some(selection), None)
        };
        Prepaint {
            line,
            scroll,
            cursor,
            selection,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepaint: &mut Prepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.input.read(cx).focus.clone();
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if let Some(selection) = prepaint.selection.take() {
                window.paint_quad(selection);
            }
            let origin = point(bounds.left() - prepaint.scroll, bounds.top());
            if let Err(error) = prepaint.line.paint(
                origin,
                window.line_height(),
                TextAlign::Left,
                None,
                window,
                cx,
            ) {
                log::warn!("could not draw a text input: {error:#}");
            }
            if focus.is_focused(window)
                && let Some(cursor) = prepaint.cursor.take()
            {
                window.paint_quad(cursor);
            }
        });
        let line = prepaint.line.clone();
        let scroll = prepaint.scroll;
        self.input.update(cx, |input, _| {
            input.last_line = Some(line);
            input.last_bounds = Some(bounds);
            input.scroll = scroll;
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = CosmicTheme::get(cx);
        let layer = theme.primary(false);
        let border = if self.focus.is_focused(window) {
            rgba(theme.accent_color())
        } else {
            rgba(layer.divider)
        };
        macro_rules! motions {
            ($element:expr, $($action:ty => $motion:ident, $select:expr;)*) => {
                $element$(.on_action(cx.listener(|this, _: &$action, window, cx| {
                    this.motion(Motion::$motion, $select, window, cx)
                })))*
            };
        }
        macro_rules! deletions {
            ($element:expr, $($action:ty => $motion:ident;)*) => {
                $element$(.on_action(cx.listener(|this, _: &$action, window, cx| {
                    this.delete(Motion::$motion, window, cx)
                })))*
            };
        }
        let field = div()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .w_full()
            .px_4()
            .py_1()
            .rounded(radius(theme.radius_xl()))
            .border_2()
            .border_color(border)
            .bg(rgba(layer.base))
            .text_color(rgba(layer.on))
            .cursor(CursorStyle::IBeam);
        let field = motions!(field,
            Left => Left, false;
            Right => Right, false;
            WordLeft => WordLeft, false;
            WordRight => WordRight, false;
            SelectLeft => Left, true;
            SelectRight => Right, true;
            SelectWordLeft => WordLeft, true;
            SelectWordRight => WordRight, true;
            Home => Home, false;
            End => End, false;
            SelectHome => Home, true;
            SelectEnd => End, true;
        );
        deletions!(field,
            Backspace => Left;
            Delete => Right;
            BackspaceWord => WordLeft;
            DeleteWord => WordRight;
        )
        .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
            this.buffer.select_all();
            cx.notify();
        }))
        .on_action(cx.listener(|_, _: &Submit, _, cx| cx.emit(TextInputEvent::Submitted)))
        .on_action(|_: &FocusNext, window, cx| window.focus_next(cx))
        .on_action(|_: &FocusPrevious, window, cx| window.focus_prev(cx))
        .on_action(cx.listener(Self::copy))
        .on_action(cx.listener(Self::cut))
        .on_action(cx.listener(Self::paste))
        .on_action(cx.listener(Self::escape))
        .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
        .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
        .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
        .on_mouse_move(cx.listener(Self::mouse_move))
        .child(Line { input: cx.entity() })
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use cosmic_theme::Theme;
    use gpui::{TestAppContext, VisualTestContext};

    use super::*;

    fn open(
        cx: &mut TestAppContext,
        build: fn(&mut Context<TextInput>) -> TextInput,
    ) -> (
        Entity<TextInput>,
        Rc<RefCell<Vec<TextInputEvent>>>,
        VisualTestContext,
    ) {
        cx.update(|cx| {
            cx.set_global(CosmicTheme(Theme::dark_default()));
            bind_keys(cx);
        });
        let (input, mut cx) = cx.add_window_view(|_, cx| build(cx));
        let events = Rc::new(RefCell::new(Vec::new()));
        cx.update(|window, cx| {
            let events = events.clone();
            cx.subscribe(&input, move |_, event: &TextInputEvent, _| {
                events.borrow_mut().push(*event)
            })
            .detach();
            let focus = input.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        cx.run_until_parked();
        (input, events, cx.clone())
    }

    fn text(input: &Entity<TextInput>, cx: &mut VisualTestContext) -> String {
        input.read_with(cx, |input, _| input.text().to_string())
    }

    #[gpui::test]
    fn only_passwords_are_announced_as_secret(cx: &mut TestAppContext) {
        for (build, secure) in [
            (
                (|cx: &mut Context<TextInput>| TextInput::new("Search", cx))
                    as fn(&mut Context<TextInput>) -> TextInput,
                false,
            ),
            (|cx| TextInput::password("Password", cx), true),
        ] {
            let (input, _, mut cx) = open(cx, build);
            let configuration = input.update_in(&mut cx, |input, window, cx| {
                input.text_input_configuration(window, cx)
            });
            assert_eq!(configuration.secure, secure);
        }
    }

    #[gpui::test]
    fn keys_edit_the_text_and_enter_submits(cx: &mut TestAppContext) {
        let (input, events, mut cx) = open(cx, |cx| TextInput::new("Search", cx));
        cx.simulate_input("helo");
        cx.simulate_keystrokes("left");
        cx.simulate_input("l");
        assert_eq!(text(&input, &mut cx), "hello");
        events.borrow_mut().clear();
        cx.simulate_keystrokes("end backspace enter");
        assert_eq!(text(&input, &mut cx), "hell");
        assert_eq!(
            *events.borrow(),
            [TextInputEvent::Changed, TextInputEvent::Submitted]
        );
    }

    #[gpui::test]
    fn cut_and_paste_go_through_the_clipboard(cx: &mut TestAppContext) {
        let (input, _, mut cx) = open(cx, |cx| TextInput::new("", cx));
        cx.simulate_input("ab");
        cx.simulate_keystrokes("ctrl-a ctrl-x");
        assert_eq!(text(&input, &mut cx), "");
        cx.simulate_keystrokes("ctrl-v ctrl-v");
        assert_eq!(text(&input, &mut cx), "abab");
    }

    #[gpui::test]
    fn a_password_never_reaches_the_clipboard(cx: &mut TestAppContext) {
        let (input, _, mut cx) = open(cx, |cx| TextInput::password("", cx));
        cx.update(|_, cx| {
            cx.write_clipboard(
                ClipboardKind::Standard,
                ClipboardItem::new_string("before".into()),
            );
        });
        cx.simulate_input("hunter2");
        cx.simulate_keystrokes("ctrl-a ctrl-c ctrl-x");
        assert_eq!(text(&input, &mut cx), "hunter2");
        let clipboard = cx.update(|_, cx| {
            cx.read_clipboard(ClipboardKind::Standard)
                .and_then(|item| item.text())
        });
        assert_eq!(clipboard.as_deref(), Some("before"));
    }

    #[gpui::test]
    fn escape_clears_the_text(cx: &mut TestAppContext) {
        let (input, _, mut cx) = open(cx, |cx| TextInput::new("", cx));
        cx.simulate_input("abc");
        cx.simulate_keystrokes("escape");
        assert_eq!(text(&input, &mut cx), "");
    }

    /// Apps that start with a saved light or dark preference call only
    /// `set_mode`, never `init`.
    #[gpui::test]
    fn editing_keys_work_when_only_the_theme_mode_was_set(cx: &mut TestAppContext) {
        cx.update(|cx| CosmicTheme::set_mode(crate::theme::Mode::Dark, cx));
        let (input, mut cx) = cx.add_window_view(|_, cx| TextInput::new("", cx));
        cx.update(|window, cx| {
            let focus = input.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        cx.run_until_parked();
        cx.simulate_input("ab");
        cx.simulate_keystrokes("left backspace");
        assert_eq!(text(&input, &mut cx), "b");
    }

    struct Parent {
        input: Entity<TextInput>,
        escapes: usize,
    }

    impl Render for Parent {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, _| {
                    this.escapes += usize::from(event.keystroke.key == "escape");
                }))
                .child(self.input.clone())
        }
    }

    #[gpui::test]
    fn escape_reaches_the_parent_when_the_input_keeps_its_text(cx: &mut TestAppContext) {
        cx.update(|cx| CosmicTheme::set_mode(crate::theme::Mode::Dark, cx));
        let (parent, mut cx) = cx.add_window_view(|_, cx| Parent {
            input: cx.new(|cx| TextInput::new("", cx).keep_text_on_escape()),
            escapes: 0,
        });
        let input = parent.read_with(&cx, |parent, _| parent.input.clone());
        cx.update(|window, cx| {
            let focus = input.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        cx.run_until_parked();
        cx.simulate_input("ab");
        cx.simulate_keystrokes("escape");
        assert_eq!(text(&input, &mut cx), "ab");
        assert_eq!(parent.read_with(&cx, |parent, _| parent.escapes), 1);
    }
}
