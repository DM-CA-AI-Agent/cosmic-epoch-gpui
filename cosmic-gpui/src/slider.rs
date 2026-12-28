// SPDX-License-Identifier: MPL-2.0

//! A horizontal slider.

use std::rc::Rc;

use gpui::{
    App, Bounds, DispatchPhase, ElementId, HitboxBehavior, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, RenderOnce, Window, canvas, div, fill,
    point, prelude::*, px, size,
};

use crate::theme::{CosmicTheme, rgba};

const HEIGHT: f32 = 24.0;
const TRACK: f32 = 4.0;
const THUMB: f32 = 16.0;

type ChangeHandler = Rc<dyn Fn(f32, &mut Window, &mut App)>;
type ReleaseHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// Picks a value from `0.0` to `1.0` by clicking or dragging. It fills the
/// width it is given.
#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    value: f32,
    mark: Option<f32>,
    on_change: Option<ChangeHandler>,
    on_release: Option<ReleaseHandler>,
}

/// Where along a slider at `bounds` the pointer at `x` is. The thumb stays
/// inside the slider, so its travel is shorter than the slider by one thumb.
fn value_at(x: Pixels, bounds: Bounds<Pixels>) -> f32 {
    let travel = f32::from(bounds.size.width) - THUMB;
    if travel <= 0.0 {
        return 0.0;
    }
    ((f32::from(x - bounds.origin.x) - THUMB / 2.0) / travel).clamp(0.0, 1.0)
}

impl Slider {
    pub fn new(id: impl Into<ElementId>, value: f32) -> Self {
        Self {
            id: id.into(),
            value: if value.is_finite() {
                value.clamp(0.0, 1.0)
            } else {
                0.0
            },
            mark: None,
            on_change: None,
            on_release: None,
        }
    }

    /// Shows a notch at `value`, such as where amplification starts.
    pub fn mark(mut self, value: f32) -> Self {
        self.mark = Some(value.clamp(0.0, 1.0));
        self
    }

    /// Called with the new value while the user picks it.
    pub fn on_change(mut self, handler: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    /// Called when the user lets go after picking a value.
    pub fn on_release(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_release = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = CosmicTheme::get(cx);
        let track = rgba(theme.background(theme.frosted_applets).divider);
        let filled = rgba(theme.accent_color());
        let thumb = rgba(theme.background(theme.frosted_applets).on);
        let (value, mark, on_change) = (self.value, self.mark, self.on_change);
        let on_release = self.on_release;
        let dragging = window.use_keyed_state(self.id.clone(), cx, |_, _| false);

        div()
            .id(self.id)
            .flex_1()
            .h(px(HEIGHT))
            .cursor_pointer()
            .child(
                canvas(
                    |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                    move |bounds, hitbox, window, _| {
                        let centre = bounds.center().y;
                        let travel = bounds.size.width - px(THUMB);
                        let thumb_x = bounds.origin.x + travel * value;
                        let bar = |from: Pixels, width: Pixels, height: f32| {
                            Bounds::new(
                                point(from, centre - px(height / 2.0)),
                                size(width, px(height)),
                            )
                        };
                        let radius = px(TRACK / 2.0);
                        window.paint_quad(
                            fill(bar(bounds.origin.x, bounds.size.width, TRACK), track)
                                .corner_radii(radius),
                        );
                        window.paint_quad(
                            fill(
                                bar(bounds.origin.x, thumb_x - bounds.origin.x + radius, TRACK),
                                filled,
                            )
                            .corner_radii(radius),
                        );
                        if let Some(mark) = mark {
                            let x = bounds.origin.x + px(THUMB / 2.0) + travel * mark;
                            window.paint_quad(fill(bar(x - px(1.0), px(2.0), 12.0), thumb));
                        }
                        window.paint_quad(
                            fill(bar(thumb_x, px(THUMB), THUMB), thumb)
                                .corner_radii(px(THUMB / 2.0)),
                        );

                        let Some(on_change) = on_change else {
                            return;
                        };
                        window.on_mouse_event({
                            let (on_change, dragging) = (on_change.clone(), dragging.clone());
                            move |event: &MouseDownEvent, phase, window, cx| {
                                if phase == DispatchPhase::Bubble
                                    && event.button == MouseButton::Left
                                    && hitbox.is_hovered(window)
                                {
                                    dragging.update(cx, |dragging, _| *dragging = true);
                                    on_change(value_at(event.position.x, bounds), window, cx);
                                }
                            }
                        });
                        window.on_mouse_event({
                            let dragging = dragging.clone();
                            move |event: &MouseMoveEvent, phase, window, cx| {
                                if phase == DispatchPhase::Bubble
                                    && *dragging.read(cx)
                                    && event.pressed_button == Some(MouseButton::Left)
                                {
                                    on_change(value_at(event.position.x, bounds), window, cx);
                                }
                            }
                        });
                        window.on_mouse_event(move |_: &MouseUpEvent, _, window, cx| {
                            if *dragging.read(cx) {
                                dragging.update(cx, |dragging, _| *dragging = false);
                                if let Some(on_release) = &on_release {
                                    on_release(window, cx);
                                }
                            }
                        });
                    },
                )
                .size_full(),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_follows_the_thumb_and_stops_at_the_ends() {
        let bounds = Bounds::new(point(px(10.0), px(0.0)), size(px(116.0), px(24.0)));
        assert_eq!(value_at(px(18.0), bounds), 0.0);
        assert_eq!(value_at(px(68.0), bounds), 0.5);
        assert_eq!(value_at(px(500.0), bounds), 1.0);
        assert_eq!(value_at(px(0.0), bounds), 0.0);
    }
}
