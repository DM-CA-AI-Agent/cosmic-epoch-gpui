// SPDX-License-Identifier: MPL-2.0

//! COSMIC's theme and widgets, drawn with GPUI.

mod buffer;
mod table;
mod text_input;
mod theme;
mod widgets;

pub use buffer::{Buffer, Motion};
pub use table::{Column, ROW_HEIGHT, Sort, Table};
pub use text_input::{TextInput, TextInputEvent};
pub use theme::{CosmicTheme, Mode, choose_theme, rgba};
pub use widgets::*;
