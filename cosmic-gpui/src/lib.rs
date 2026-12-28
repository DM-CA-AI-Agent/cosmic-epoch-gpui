// SPDX-License-Identifier: MPL-2.0

//! COSMIC's theme and widgets, drawn with GPUI.

mod search;
mod table;
mod theme;
mod widgets;

pub use search::{SearchChanged, SearchInput};
pub use table::{Column, ROW_HEIGHT, Sort, Table};
pub use theme::{CosmicTheme, Mode, choose_theme, rgba};
pub use widgets::*;
