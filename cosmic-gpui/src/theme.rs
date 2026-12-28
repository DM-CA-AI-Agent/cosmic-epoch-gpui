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
/// If any setting is broken, the whole default theme is used so that colours stay
/// consistent. The user's light or dark mode is kept. Settings that were simply
/// never written are not errors.
pub fn choose_theme(loaded: Result<Theme, (Vec<cosmic_config::Error>, Theme)>) -> Theme {
    let (errors, partial) = match loaded {
        Ok(theme) => return theme,
        Err(failed) => failed,
    };
    let broken: Vec<_> = errors.iter().filter(|error| error.is_err()).collect();
    if broken.is_empty() {
        return partial;
    }
    log::warn!("using the default theme, could not load the user's: {broken:?}");
    if partial.is_dark {
        Theme::dark_default()
    } else {
        Theme::light_default()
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

    fn edited_light_theme() -> Theme {
        let mut theme = Theme::light_default();
        theme.name = "edited".into();
        theme
    }

    #[test]
    fn broken_theme_falls_back_to_a_whole_default_of_the_same_mode() {
        let error = cosmic_config::Error::from(std::io::Error::other("unreadable"));
        let chosen = choose_theme(Err((vec![error], edited_light_theme())));
        assert_eq!(chosen.name, Theme::light_default().name);
        assert!(!chosen.is_dark);
    }

    #[test]
    fn settings_that_were_never_written_do_not_discard_the_theme() {
        let missing = cosmic_config::Error::NotFound;
        let chosen = choose_theme(Err((vec![missing], edited_light_theme())));
        assert_eq!(chosen.name, "edited");
    }
}
