// SPDX-License-Identifier: MPL-2.0

//! Picking a color from a square of saturation and value, and a hue bar.

use std::rc::Rc;

use gpui::{
    App, Bounds, DispatchPhase, ElementId, HitboxBehavior, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, RenderOnce, Rgba, Window, canvas,
    div, fill, linear_color_stop, linear_gradient, outline, point, prelude::*, px, size,
};

const AREA: f32 = 160.0;
const BAR: f32 = 20.0;
const THUMB: f32 = 12.0;

/// A color as hue, saturation and value, each from `0.0` to `1.0`. It is kept
/// apart from RGB so the hue survives while a color is gray or black.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hsv {
    pub h: f32,
    pub s: f32,
    pub v: f32,
}

impl Hsv {
    pub fn from_rgb(r: f32, g: f32, b: f32) -> Self {
        let max = r.max(g).max(b);
        let range = max - r.min(g).min(b);
        let h = if range == 0.0 {
            0.0
        } else if max == r {
            ((g - b) / range).rem_euclid(6.0)
        } else if max == g {
            (b - r) / range + 2.0
        } else {
            (r - g) / range + 4.0
        };
        Self {
            h: h / 6.0,
            s: if max == 0.0 { 0.0 } else { range / max },
            v: max,
        }
    }

    /// Red, green and blue, each from `0.0` to `1.0`.
    pub fn to_rgb(self) -> [f32; 3] {
        [5.0, 3.0, 1.0].map(|offset| {
            let k = (offset + self.h * 6.0).rem_euclid(6.0);
            self.v - self.v * self.s * k.min(4.0 - k).clamp(0.0, 1.0)
        })
    }

    pub fn rgba(self) -> Rgba {
        let [r, g, b] = self.to_rgb();
        Rgba { r, g, b, a: 1.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Area,
    Hue,
}

type ChangeHandler = Rc<dyn Fn(Hsv, &mut Window, &mut App)>;

/// Shows `color` and lets the user pick another by clicking or dragging. The
/// view keeps the color and passes it back in.
#[derive(IntoElement)]
pub struct ColorPicker {
    id: ElementId,
    color: Hsv,
    on_change: ChangeHandler,
    on_release: ChangeHandler,
}

/// Where `position` is within `bounds`, stopping at the edges.
fn fraction(position: Point<Pixels>, bounds: Bounds<Pixels>) -> (f32, f32) {
    let along = |offset: Pixels, length: Pixels| {
        if length <= px(0.0) {
            0.0
        } else {
            (f32::from(offset) / f32::from(length)).clamp(0.0, 1.0)
        }
    };
    (
        along(position.x - bounds.origin.x, bounds.size.width),
        along(position.y - bounds.origin.y, bounds.size.height),
    )
}

fn picked(color: Hsv, part: Part, position: Point<Pixels>, bounds: Bounds<Pixels>) -> Hsv {
    let (x, y) = fraction(position, bounds);
    match part {
        Part::Area => Hsv {
            s: x,
            v: 1.0 - y,
            ..color
        },
        Part::Hue => Hsv { h: x, ..color },
    }
}

fn thumb(at: Point<Pixels>, color: Rgba, window: &mut Window) {
    let bounds = Bounds::new(
        point(at.x - px(THUMB / 2.0), at.y - px(THUMB / 2.0)),
        size(px(THUMB), px(THUMB)),
    );
    let radius = px(THUMB / 2.0);
    window.paint_quad(fill(bounds, color).corner_radii(radius));
    // A dark ring around a light one stays visible on any color.
    window.paint_quad(
        outline(bounds, gpui::white(), gpui::BorderStyle::Solid)
            .corner_radii(radius)
            .border_widths(px(2.0)),
    );
    window.paint_quad(
        outline(
            bounds.dilate(px(1.0)),
            gpui::black(),
            gpui::BorderStyle::Solid,
        )
        .corner_radii(radius + px(1.0))
        .border_widths(px(1.0)),
    );
}

impl ColorPicker {
    /// `on_change` follows the pointer and `on_release` gets the color the
    /// user settled on.
    pub fn new(
        id: impl Into<ElementId>,
        color: Hsv,
        on_change: impl Fn(Hsv, &mut Window, &mut App) + 'static,
        on_release: impl Fn(Hsv, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            color,
            on_change: Rc::new(on_change),
            on_release: Rc::new(on_release),
        }
    }
}

impl RenderOnce for ColorPicker {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = self.color;
        // What is being dragged, and the last color picked while doing so.
        let drag = window.use_keyed_state(self.id.clone(), cx, |_, _| None::<(Part, Hsv)>);
        let (on_change, on_release) = (self.on_change, self.on_release);

        let part = move |part: Part, height: f32| {
            let (drag, on_change) = (drag.clone(), on_change.clone());
            let on_release = on_release.clone();
            canvas(
                |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                move |bounds, hitbox, window, _| {
                    let at = match part {
                        Part::Area => {
                            let hue = Hsv {
                                s: 1.0,
                                v: 1.0,
                                ..color
                            };
                            window.paint_quad(fill(
                                bounds,
                                linear_gradient(
                                    90.0,
                                    linear_color_stop(gpui::white(), 0.0),
                                    linear_color_stop(hue.rgba(), 1.0),
                                ),
                            ));
                            window.paint_quad(fill(
                                bounds,
                                linear_gradient(
                                    180.0,
                                    linear_color_stop(gpui::transparent_black(), 0.0),
                                    linear_color_stop(gpui::black(), 1.0),
                                ),
                            ));
                            bounds.origin
                                + point(
                                    bounds.size.width * color.s,
                                    bounds.size.height * (1.0 - color.v),
                                )
                        }
                        Part::Hue => {
                            let width = bounds.size.width / 6.0;
                            let hue = |step: u8| {
                                Hsv {
                                    h: f32::from(step) / 6.0,
                                    s: 1.0,
                                    v: 1.0,
                                }
                                .rgba()
                            };
                            for step in 0..6u8 {
                                let from = bounds.origin.x + width * f32::from(step);
                                window.paint_quad(fill(
                                    Bounds::new(
                                        point(from, bounds.origin.y),
                                        size(width, bounds.size.height),
                                    ),
                                    linear_gradient(
                                        90.0,
                                        linear_color_stop(hue(step), 0.0),
                                        linear_color_stop(hue(step + 1), 1.0),
                                    ),
                                ));
                            }
                            point(
                                bounds.origin.x + bounds.size.width * color.h,
                                bounds.center().y,
                            )
                        }
                    };
                    thumb(at, color.rgba(), window);

                    window.on_mouse_event({
                        let (drag, on_change) = (drag.clone(), on_change.clone());
                        move |event: &MouseDownEvent, phase, window, cx| {
                            if phase == DispatchPhase::Bubble
                                && event.button == MouseButton::Left
                                && hitbox.is_hovered(window)
                            {
                                let next = picked(color, part, event.position, bounds);
                                drag.update(cx, |drag, _| *drag = Some((part, next)));
                                on_change(next, window, cx);
                            }
                        }
                    });
                    window.on_mouse_event({
                        let (drag, on_change) = (drag.clone(), on_change.clone());
                        move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase == DispatchPhase::Bubble
                                && event.pressed_button == Some(MouseButton::Left)
                                && let Some((dragged, last)) = *drag.read(cx)
                                && dragged == part
                            {
                                let next = picked(last, part, event.position, bounds);
                                drag.update(cx, |drag, _| *drag = Some((part, next)));
                                on_change(next, window, cx);
                            }
                        }
                    });
                    window.on_mouse_event(move |event: &MouseUpEvent, _, window, cx| {
                        if let Some((dragged, last)) = *drag.read(cx)
                            && dragged == part
                        {
                            drag.update(cx, |drag, _| *drag = None);
                            on_release(picked(last, part, event.position, bounds), window, cx);
                        }
                    });
                },
            )
            .w_full()
            .h(px(height))
        };

        div()
            .id(self.id)
            .w_full()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .cursor_pointer()
            .child(part(Part::Area, AREA))
            .child(part(Part::Hue, BAR))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_survive_the_trip_through_hsv() {
        for rgb in [
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.2, 0.4, 0.8],
            [0.9, 0.1, 0.6],
            [0.5, 0.5, 0.5],
            [0.0, 0.0, 0.0],
        ] {
            let back = Hsv::from_rgb(rgb[0], rgb[1], rgb[2]).to_rgb();
            for (a, b) in rgb.into_iter().zip(back) {
                assert!((a - b).abs() < 0.001, "{rgb:?} became {back:?}");
            }
        }
    }

    #[test]
    fn a_drag_past_the_edge_stops_there() {
        let bounds = Bounds::new(point(px(10.0), px(10.0)), size(px(100.0), px(50.0)));
        let color = Hsv {
            h: 0.5,
            s: 0.5,
            v: 0.5,
        };
        let corner = picked(color, Part::Area, point(px(500.0), px(-5.0)), bounds);
        assert_eq!((corner.h, corner.s, corner.v), (0.5, 1.0, 1.0));
        let start = picked(color, Part::Hue, point(px(0.0), px(0.0)), bounds);
        assert_eq!((start.h, start.s, start.v), (0.0, 0.5, 0.5));
    }
}
