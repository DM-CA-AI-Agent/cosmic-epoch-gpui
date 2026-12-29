// SPDX-License-Identifier: MPL-2.0

//! What an app says about itself.

use gpui::{App, Div, ElementId, SharedString, div, prelude::*, px};

use crate::{Button, ButtonKind, CosmicTheme, caption, heading, icon, lookup_icon, rgba};

/// The app's icon, name and version, then its license and a button for each link.
pub fn about(
    app_id: &str,
    name: SharedString,
    version: &'static str,
    license: &'static str,
    links: [(SharedString, String); 2],
    cx: &App,
) -> Div {
    let color = rgba(CosmicTheme::get(cx).background(false).on);
    let logo = lookup_icon(app_id).map(|path| icon(path, px(128.0), color));
    let buttons = links.into_iter().enumerate().map(|(index, (label, url))| {
        Button::new(ElementId::from(("about-link", index)), label)
            .kind(ButtonKind::Text)
            .on_click(move |_, _, cx| cx.open_url(&url))
    });
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.0))
        .children(logo)
        .child(heading(name))
        .child(caption(version))
        .child(caption(license))
        .children(buttons)
}
