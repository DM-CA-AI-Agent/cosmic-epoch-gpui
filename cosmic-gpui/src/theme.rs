// SPDX-License-Identifier: MPL-2.0

use cosmic_config::CosmicConfigEntry;
use cosmic_theme::{Theme, ThemeMode, palette::Srgba};
use futures::{StreamExt, channel::mpsc};
use gpui::{App, AsyncApp, Global, Pixels, Rgba, SharedString, px};

/// The user's COSMIC theme, stored as a GPUI global so any widget can read it.
pub struct CosmicTheme(pub Theme);

impl Global for CosmicTheme {}

impl CosmicTheme {
    /// Loads the active theme from the user's COSMIC settings and installs it.
    pub fn init(cx: &mut App) {
        Self::set_mode(Mode::System, cx);
    }

    /// Reloads the theme whenever the user changes it in COSMIC's settings.
    /// Call once, after [`CosmicTheme::init`].
    pub fn follow_changes(cx: &mut App) {
        let (sender, mut changes) = mpsc::unbounded();
        let watchers: Vec<_> = [
            ThemeMode::config(),
            Theme::dark_config(),
            Theme::light_config(),
        ]
        .into_iter()
        .filter_map(|config| {
            let sender = sender.clone();
            config
                .and_then(|config| {
                    config.watch(move |_, _| {
                        sender.unbounded_send(()).ok();
                    })
                })
                .map_err(|error| log::warn!("not following theme changes: {error}"))
                .ok()
        })
        .collect();
        cx.spawn(async move |cx: &mut AsyncApp| {
            // The files are watched for as long as the watchers live.
            let _watchers = watchers;
            while changes.next().await.is_some() {
                cx.update(|cx| {
                    let mode = cx.global::<ActiveMode>().0;
                    Self::set_mode(mode, cx);
                });
            }
        })
        .detach();
    }

    /// Installs the user's theme for `mode` and redraws every window.
    pub fn set_mode(mode: Mode, cx: &mut App) {
        // An app may start here without calling `init`, so bind the widgets'
        // keys the first time either of them runs.
        if !cx.has_global::<ActiveMode>() {
            crate::text_input::bind_keys(cx);
        }
        cx.set_global(ActiveMode(mode));
        let dark = match mode {
            Mode::System => desktop_prefers_dark(),
            Mode::Dark => true,
            Mode::Light => false,
        };
        cx.set_global(Self(choose_theme(load(dark), dark)));
        cx.refresh_windows();
    }

    pub fn get(cx: &App) -> &Theme {
        &cx.global::<Self>().0
    }

    pub fn font_family(cx: &App) -> SharedString {
        Self::get(cx).font.family.clone().into()
    }
}

struct ActiveMode(Mode);

impl Global for ActiveMode {}

/// Which of the user's themes to show.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Mode {
    /// Follow the desktop's light or dark setting.
    #[default]
    System,
    Dark,
    Light,
}

/// The desktop's light or dark setting. Dark when it cannot be read, as COSMIC does.
fn desktop_prefers_dark() -> bool {
    ThemeMode::config()
        .and_then(|config| ThemeMode::is_dark(&config))
        .unwrap_or(true)
}

// The shape is cosmic-theme's own, so that its partial themes reach `choose_theme`.
//
// Not `Theme::get_active`: that gives up on the user's theme when the light or
// dark setting has never been written.
#[allow(clippy::result_large_err)]
fn load(dark: bool) -> Result<Theme, (Vec<cosmic_config::Error>, Theme)> {
    let (config, fallback) = if dark {
        (Theme::dark_config(), Theme::dark_default())
    } else {
        (Theme::light_config(), Theme::light_default())
    };
    match config {
        Ok(config) => Theme::get_entry(&config),
        Err(error) => Err((vec![error], fallback)),
    }
}

/// Decides which theme to use when loading the user's settings, given whether a
/// dark or a light one was asked for.
///
/// If any setting is broken, or the result is not of the mode asked for, the whole
/// default theme of that mode is used so that colours stay consistent. Settings
/// that were simply never written are not errors.
pub fn choose_theme(
    loaded: Result<Theme, (Vec<cosmic_config::Error>, Theme)>,
    dark: bool,
) -> Theme {
    let (errors, partial) = match loaded {
        Ok(theme) => (Vec::new(), theme),
        Err(failed) => failed,
    };
    let broken: Vec<_> = errors.iter().filter(|error| error.is_err()).collect();
    if !broken.is_empty() {
        log::warn!("using the default theme, could not load the user's: {broken:?}");
    } else if partial.is_dark == dark {
        return partial;
    }
    if dark {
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
pub fn radius(corners: [f32; 4]) -> Pixels {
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
        let chosen = choose_theme(Err((vec![error], edited_light_theme())), false);
        assert_eq!(chosen.name, Theme::light_default().name);
        assert!(!chosen.is_dark);
    }

    #[test]
    fn settings_that_were_never_written_do_not_discard_the_theme() {
        let missing = cosmic_config::Error::NotFound;
        let chosen = choose_theme(Err((vec![missing], edited_light_theme())), false);
        assert_eq!(chosen.name, "edited");
    }

    #[test]
    fn a_light_theme_that_was_never_saved_is_still_light() {
        // cosmic-theme fills the gaps from its generic default, which is dark.
        let missing = cosmic_config::Error::NotFound;
        let chosen = choose_theme(Err((vec![missing], Theme::dark_default())), false);
        assert!(!chosen.is_dark);
    }
}
