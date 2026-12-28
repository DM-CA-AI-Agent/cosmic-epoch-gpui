// SPDX-License-Identifier: MPL-2.0

use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, App, ClickEvent, Div, ElementId, FontWeight, IntoElement,
    PathBuilder, Pixels, RenderOnce, Rgba, SharedString, Stateful, Window, canvas, div, point,
    prelude::*, px, relative,
};

use crate::theme::{CosmicTheme, radius, rgba};

fn styled_text(text: impl Into<SharedString>, size: f32, line: f32, weight: FontWeight) -> Div {
    div()
        .text_size(px(size))
        .line_height(px(line))
        .font_weight(weight)
        .child(text.into())
}

// Sizes match libcosmic's `widget::text` helpers.
pub fn title3(text: impl Into<SharedString>) -> Div {
    styled_text(text, 24.0, 36.0, FontWeight::BOLD)
}

pub fn title4(text: impl Into<SharedString>) -> Div {
    styled_text(text, 20.0, 30.0, FontWeight::BOLD)
}

pub fn heading(text: impl Into<SharedString>) -> Div {
    styled_text(text, 14.0, 21.0, FontWeight::BOLD)
}

pub fn body(text: impl Into<SharedString>) -> Div {
    styled_text(text, 14.0, 21.0, FontWeight::NORMAL)
}

pub fn caption(text: impl Into<SharedString>) -> Div {
    styled_text(text, 12.0, 17.0, FontWeight::NORMAL)
}

/// A rounded panel on the theme's primary layer.
pub fn card(cx: &App) -> Div {
    let theme = CosmicTheme::get(cx);
    let layer = theme.primary(false);
    div()
        .flex()
        .flex_col()
        .gap(px(theme.space_xxs().into()))
        .p(px(theme.space_s().into()))
        .rounded(radius(theme.radius_s()))
        .bg(rgba(layer.base))
        .text_color(rgba(layer.on))
}

pub fn divider(cx: &App) -> Div {
    let theme = CosmicTheme::get(cx);
    div()
        .h(px(1.0))
        .w_full()
        .bg(rgba(theme.primary(false).divider))
}

/// A horizontal progress bar. `fraction` is clamped to 0..=1.
pub fn progress_bar(fraction: f32, cx: &App) -> Div {
    let theme = CosmicTheme::get(cx);
    div()
        .h(px(4.0))
        .w_full()
        .rounded(px(2.0))
        .bg(rgba(theme.primary(false).divider))
        .child(
            div()
                .h_full()
                .w(relative(clamp_fraction(fraction)))
                .rounded(px(2.0))
                .bg(rgba(theme.accent_color())),
        )
}

fn clamp_fraction(fraction: f32) -> f32 {
    if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// A line graph of `values`, scaled so that `max` touches the top.
pub fn line_graph(values: Vec<f32>, max: f32, height: Pixels, cx: &App) -> impl IntoElement {
    let color = rgba(CosmicTheme::get(cx).accent_color());
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let points = graph_points(&values, max);
            let mut path = PathBuilder::stroke(px(2.0));
            for (i, (x, y)) in points.iter().enumerate() {
                let at = point(
                    bounds.left() + bounds.size.width * *x,
                    bounds.top() + bounds.size.height * *y,
                );
                if i == 0 {
                    path.move_to(at);
                } else {
                    path.line_to(at);
                }
            }
            if points.len() > 1
                && let Ok(path) = path.build()
            {
                window.paint_path(path, color);
            }
        },
    )
    .w_full()
    .h(height)
}

/// Positions in the unit square, with y growing downwards as on screen.
fn graph_points(values: &[f32], max: f32) -> Vec<(f32, f32)> {
    let last = values.len().saturating_sub(1).max(1) as f32;
    values
        .iter()
        .enumerate()
        .map(|(i, value)| {
            let level = if max > 0.0 { value / max } else { 0.0 };
            (i as f32 / last, 1.0 - clamp_fraction(level))
        })
        .collect()
}

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// A sidebar entry that highlights when it is the current page.
#[derive(IntoElement)]
pub struct NavItem {
    id: ElementId,
    label: SharedString,
    active: bool,
    on_click: Option<ClickHandler>,
}

impl NavItem {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            active: false,
            on_click: None,
        }
    }

    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for NavItem {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = CosmicTheme::get(cx);
        let colors = &theme.text_button;
        let (hover, pressed) = (rgba(colors.hover), rgba(colors.pressed));
        let item: Stateful<Div> = div()
            .id(self.id)
            .px(px(theme.space_s().into()))
            .py(px(theme.space_xxs().into()))
            .rounded(radius(theme.radius_xl()))
            .cursor_pointer()
            .child(self.label);
        item.map(|item| {
            if self.active {
                item.bg(rgba(colors.selected))
                    .text_color(rgba(theme.accent_text_color()))
            } else {
                item.hover(move |s| s.bg(hover))
            }
        })
        .active(move |s| s.bg(pressed))
        .when_some(self.on_click, |item, handler| item.on_click(handler))
    }
}

/// The window layout COSMIC apps share: a sidebar next to the content.
pub fn app_shell(sidebar: Vec<AnyElement>, content: impl IntoElement, cx: &App) -> Div {
    let theme = CosmicTheme::get(cx);
    let background = theme.background(false);
    let gap = px(theme.space_xxs().into());
    let pad = px(theme.space_s().into());
    div()
        .flex()
        .size_full()
        .font_family(CosmicTheme::font_family(cx))
        .text_size(px(14.0))
        .bg(rgba(background.base))
        .text_color(rgba(background.on))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .w(px(200.0))
                .gap(gap)
                .p(pad)
                .children(sidebar),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .p(pad)
                .child(content),
        )
}

/// Content that scrolls when it is taller than the space it is given.
pub fn scroll(id: impl Into<ElementId>, content: impl IntoElement) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .child(content)
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ButtonKind {
    #[default]
    Standard,
    /// The action a dialog expects.
    Suggested,
    Destructive,
    Text,
}

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    kind: ButtonKind,
    selected: bool,
    disabled: bool,
    tab_index: isize,
    on_click: Option<ClickHandler>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            kind: ButtonKind::Standard,
            selected: false,
            disabled: false,
            tab_index: 0,
            on_click: None,
        }
    }

    /// Where the button comes when Tab moves between controls.
    pub fn tab_index(mut self, tab_index: isize) -> Self {
        self.tab_index = tab_index;
        self
    }

    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }

    /// A button that can't be pressed yet.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = CosmicTheme::get(cx);
        let colors = match self.kind {
            ButtonKind::Standard => &theme.button,
            ButtonKind::Suggested => &theme.accent_button,
            ButtonKind::Destructive => &theme.destructive_button,
            ButtonKind::Text => &theme.text_button,
        };
        let (hover, pressed) = (rgba(colors.hover), rgba(colors.pressed));
        // The text colour of the surface, which stands out on every kind of button.
        let ring = rgba(theme.background(false).on);
        let base = rgba(colors.base);
        let button = div()
            .id(self.id)
            .border_2()
            .border_color(base)
            .focus_visible(move |s| s.border_color(ring))
            .flex()
            .flex_shrink_0()
            .justify_center()
            .px(px(theme.space_s().into()))
            .py(px(theme.space_xxxs().into()))
            .rounded(radius(theme.radius_xl()))
            .bg(rgba(colors.base))
            .text_color(rgba(colors.on))
            .when(self.selected, |b| {
                b.bg(rgba(colors.selected))
                    .text_color(rgba(theme.accent_text_color()))
            })
            .child(self.label);
        if self.disabled {
            return button.opacity(0.5);
        }
        button
            // Focusable, so that Enter and Space press it.
            .tab_index(self.tab_index)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .active(move |s| s.bg(pressed))
            .when_some(self.on_click, |b, handler| b.on_click(handler))
    }
}

/// A filled line graph over a grid. Points are in the unit square, y growing downwards.
pub fn area_graph(points: Vec<(f32, f32)>, height: Pixels, cx: &App) -> impl IntoElement {
    let theme = CosmicTheme::get(cx);
    let line = rgba(theme.accent_color());
    let mut fill = line;
    fill.a *= 0.5;
    let background = rgba(theme.bg_component_color());
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            window.paint_quad(gpui::fill(bounds, background));
            let at = |x: f32, y: f32| {
                point(
                    bounds.left() + bounds.size.width * x,
                    bounds.top() + bounds.size.height * y,
                )
            };
            // Grid: six columns (ten seconds each) and five rows.
            let columns = (1..6).map(|i| (at(i as f32 / 6.0, 0.0), at(i as f32 / 6.0, 1.0)));
            let rows = (1..5).map(|i| (at(0.0, i as f32 / 5.0), at(1.0, i as f32 / 5.0)));
            for (from, to) in columns.chain(rows) {
                let mut grid = PathBuilder::stroke(px(1.0));
                grid.move_to(from);
                grid.line_to(to);
                if let Ok(grid) = grid.build() {
                    window.paint_path(grid, fill);
                }
            }
            let (Some(first), Some(last)) = (points.first(), points.last()) else {
                return;
            };
            if points.len() < 2 {
                return;
            }
            let mut area = PathBuilder::fill();
            area.move_to(at(first.0, 1.0));
            let mut stroke = PathBuilder::stroke(px(1.5));
            stroke.move_to(at(first.0, first.1));
            for &(x, y) in &points {
                area.line_to(at(x, y));
                stroke.line_to(at(x, y));
            }
            area.line_to(at(last.0, 1.0));
            area.close();
            if let Ok(area) = area.build() {
                window.paint_path(area, fill);
            }
            if let Ok(stroke) = stroke.build() {
                window.paint_path(stroke, line);
            }
        },
    )
    .w_full()
    .h(height)
}

/// Three dots which light up in turn, for work of unknown length.
pub fn spinner(id: impl Into<ElementId>, color: Rgba) -> impl IntoElement {
    let dots = (0..3).map(move |_| div().size(px(4.0)).rounded_full().bg(color));
    div()
        .flex()
        .flex_none()
        .gap(px(3.0))
        .children(dots)
        .with_animation(
            id,
            Animation::new(Duration::from_millis(900)).repeat(),
            |row, delta| row.opacity(0.35 + 0.65 * (1.0 - (2.0 * delta - 1.0).abs())),
        )
}

/// An on/off switch. Add `on_click` to flip it.
pub fn switch(id: impl Into<ElementId>, on: bool, cx: &App) -> Stateful<Div> {
    let theme = CosmicTheme::get(cx);
    let track = if on {
        theme.accent_button.base
    } else {
        theme.background(false).divider
    };
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .when(on, |d| d.justify_end())
        .w(px(48.0))
        .h(px(24.0))
        .p(px(2.0))
        .rounded_full()
        .bg(rgba(track))
        .cursor_pointer()
        .child(
            div()
                .size(px(20.0))
                .rounded_full()
                .bg(rgba(theme.accent_button.on)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fraction_is_clamped_and_never_nan() {
        assert_eq!(clamp_fraction(1.5), 1.0);
        assert_eq!(clamp_fraction(-1.0), 0.0);
        assert_eq!(clamp_fraction(f32::NAN), 0.0);
    }

    #[test]
    fn graph_spans_the_width_and_puts_the_maximum_on_top() {
        assert_eq!(
            graph_points(&[0.0, 50.0, 100.0], 100.0),
            vec![(0.0, 1.0), (0.5, 0.5), (1.0, 0.0)]
        );
    }

    #[test]
    fn graph_with_no_scale_stays_on_the_baseline() {
        assert_eq!(graph_points(&[3.0], 0.0), vec![(0.0, 1.0)]);
    }
}
