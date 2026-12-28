// SPDX-License-Identifier: MPL-2.0

//! COSMIC's theme and widgets, drawn with GPUI.

mod table;
mod theme;
mod widgets;

pub use table::{Column, Sort, Table};
pub use theme::{CosmicTheme, choose_theme, rgba};
pub use widgets::*;
