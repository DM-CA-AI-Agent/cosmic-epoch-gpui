// SPDX-License-Identifier: MPL-2.0

use cosmic_theme::{Theme, palette::Srgba};
use gpui::{App, Global, Pixels, Rgba, SharedString, px};

/// The user's COSMIC theme, stored as a GPUI global so any widget can read it.
pub struct CosmicTheme(pub Theme);

impl Global for CosmicTheme {}

impl CosmicTheme {
    /// Loads the active theme from the user's COSMIC settings and installs it.
    pub fn init(cx: &mut App) {
        cx.set_global(Self(choose_theme(Theme::get_active())));
    }

    pub fn get(cx: &App) -> &Theme {
        &cx.global::<Self>().0
    }

    pub fn font_family(cx: &App) -> SharedString {
        Self::get(cx).font.family.clone().into()
    }
}

/// Decides which theme to use when loading the user's settings.
///
/// A failed load still carries a best-effort theme: every setting that could be
/// read, with defaults for the rest.
pub fn choose_theme(loaded: Result<Theme, (Vec<cosmic_config::Error>, Theme)>) -> Theme {
    // TODO(Daniel): choose the policy for a partly broken theme. See the thread.
    match loaded {
        Ok(theme) => theme,
        Err((_errors, partial)) => partial,
    }
}

/// Converts a COSMIC colour to a GPUI colour.
pub fn rgba(color: Srgba) -> Rgba {
    Rgba {
        r: color.red,
        g: color.green,
        b: color.blue,
        a: color.alpha,
    }
}

/// COSMIC gives each corner radius as four values. The first is used for all corners.
pub(crate) fn radius(corners: [f32; 4]) -> Pixels {
    px(corners[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_channels_keep_their_order() {
        let c = rgba(Srgba::new(0.1, 0.2, 0.3, 0.4));
        assert_eq!((c.r, c.g, c.b, c.a), (0.1, 0.2, 0.3, 0.4));
    }

    #[test]
    fn partial_theme_is_kept_when_loading_reports_errors() {
        let partial = Theme::light_default();
        let chosen = choose_theme(Err((Vec::new(), partial)));
        assert!(!chosen.is_dark);
    }
}
