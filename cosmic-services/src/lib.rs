// SPDX-License-Identifier: MPL-2.0

//! The system state COSMIC's shell shows, as plain async streams.
//!
//! Upstream ships these as `iced` subscriptions. These need only a tokio
//! runtime, so that any front end can use them.

#[cfg(feature = "accessibility")]
pub mod accessibility;
pub mod airplane_mode;
#[cfg(feature = "applications")]
pub mod applications;
pub mod brightness;
pub mod upower;
