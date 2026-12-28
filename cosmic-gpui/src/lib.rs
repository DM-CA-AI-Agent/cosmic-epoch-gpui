// SPDX-License-Identifier: MPL-2.0

//! COSMIC's theme and widgets, drawn with GPUI.

mod about;
#[cfg(feature = "activation")]
mod activation;
#[cfg(feature = "activation")]
pub use activation::activation_token;
#[cfg(feature = "applet")]
pub mod applet;
mod buffer;
mod color_picker;
mod dropdown;
mod icon;
#[cfg(feature = "single-instance")]
mod single_instance;
mod slider;
mod table;
mod text_input;
mod theme;
mod widgets;
mod window;

pub use about::about;
pub use buffer::{Buffer, Motion};
pub use color_picker::{ColorPicker, Hsv};
pub use dropdown::{Dropdown, OpenDropdown};
pub use icon::{icon, lookup_icon, lookup_themed_icon, rgba_image};
#[cfg(feature = "single-instance")]
pub use single_instance::{Activation, Instance, single_instance};
pub use slider::Slider;
pub use table::{Column, ROW_HEIGHT, Sort, Table};
pub use text_input::{TextInput, TextInputEvent, form};
pub use theme::{CosmicTheme, Mode, choose_theme, radius, rgba};
pub use widgets::*;
pub use window::*;
