// SPDX-License-Identifier: MPL-2.0

//! What an applet needs to live in the COSMIC panel.
//!
//! The panel is a small compositor. An applet is a client of it with one window
//! sized to sit in the panel, plus popups, and it learns how the panel is set up
//! from `COSMIC_PANEL_*` environment variables.

use std::cell::Cell;
use std::future::Future;
use std::os::fd::{FromRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub use crate::activation::activation_token;
use cosmic_config::{Config, CosmicConfigEntry};
pub use cosmic_panel_config::{CosmicPanelBackground, PanelAnchor, PanelSize};
use futures::{StreamExt, channel::mpsc};
use gpui::{
    AnyElement, AnyWindowHandle, App, Bounds, Context, Corners, Div, ElementId, Entity, Pixels,
    Point, Render, SharedString, Size, Stateful, Task, Window, WindowBackgroundAppearance,
    WindowBounds, WindowDecorations, WindowHandle, WindowKind, WindowOptions, div, point,
    popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions},
    prelude::*,
    px, size,
};

use crate::{CosmicTheme, Mode, rgba, theme::radius};

/// How wide COSMIC's applet popups are.
pub const POPUP_WIDTH: Pixels = px(360.0);
/// The gap between the panel and a popup.
const POPUP_GAP: Pixels = px(4.0);
const TOOLTIP_DELAY: Duration = Duration::from_millis(100);

/// The panel an applet is running in.
#[derive(Clone, Debug)]
pub struct Applet {
    pub size: PanelSize,
    pub anchor: PanelAnchor,
    pub spacing: u32,
    pub background: CosmicPanelBackground,
    pub output_name: String,
    /// The panel's name, such as `Panel` or `Dock`.
    pub panel_name: String,
}

impl Applet {
    pub fn from_env() -> Self {
        Self::from_vars(|name| std::env::var(name).ok())
    }

    /// Anything missing or unreadable takes the panel's usual value.
    pub fn from_vars(var: impl Fn(&str) -> Option<String>) -> Self {
        fn parse<T: serde::de::DeserializeOwned>(value: Option<String>) -> Option<T> {
            ron::from_str(&value?).ok()
        }
        Self {
            size: parse(var("COSMIC_PANEL_SIZE")).unwrap_or(PanelSize::S),
            anchor: parse(var("COSMIC_PANEL_ANCHOR")).unwrap_or(PanelAnchor::Top),
            spacing: parse(var("COSMIC_PANEL_SPACING")).unwrap_or(4),
            background: parse(var("COSMIC_PANEL_BACKGROUND"))
                .unwrap_or(CosmicPanelBackground::ThemeDefault),
            output_name: var("COSMIC_PANEL_OUTPUT").unwrap_or_default(),
            panel_name: var("COSMIC_PANEL_NAME").unwrap_or_default(),
        }
    }

    pub fn is_horizontal(&self) -> bool {
        matches!(self.anchor, PanelAnchor::Top | PanelAnchor::Bottom)
    }

    pub fn icon_size(&self, symbolic: bool) -> Pixels {
        px(self.size.get_applet_icon_size(symbolic) as f32)
    }

    /// Space around the icon, as `(left and right, top and bottom)`. The panel
    /// gives more room along its length than across it.
    pub fn padding(&self) -> (Pixels, Pixels) {
        let along = px(f32::from(self.size.get_applet_shrinkable_padding(true)));
        let across = px(f32::from(self.size.get_applet_padding(true)));
        if self.is_horizontal() {
            (along, across)
        } else {
            (across, along)
        }
    }

    /// The size of an applet that shows one icon.
    pub fn window_size(&self) -> Size<Pixels> {
        let icon = self.icon_size(true);
        let (x, y) = self.padding();
        size(icon + x * 2.0, icon + y * 2.0)
    }

    pub fn theme_mode(&self) -> Mode {
        match self.background {
            CosmicPanelBackground::Dark => Mode::Dark,
            CosmicPanelBackground::Light => Mode::Light,
            _ => Mode::System,
        }
    }

    /// Runs the applet: one window in the panel showing the view `build` makes,
    /// until the panel closes it.
    pub fn run<V: Render + 'static>(
        self,
        app_id: &'static str,
        build: impl FnOnce(Applet, &mut Window, &mut App) -> Entity<V> + 'static,
    ) {
        keep_privileged_socket_private();
        gpui_platform::application().run(move |cx: &mut App| {
            self.init_theme(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let applet = self.clone();
            let opening = self.open(app_id, cx, move |window, cx| build(applet, window, cx));
            cx.spawn(async move |cx| {
                if let Err(error) = opening.await {
                    log::error!("could not open the applet's window: {error:#}");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
    }

    /// The text size that goes with the panel's size.
    pub fn text(&self, text: impl Into<SharedString>) -> Div {
        let text = text.into();
        match self.size {
            PanelSize::XL => crate::title3(text),
            PanelSize::L => crate::title4(text),
            PanelSize::M => crate::heading(text),
            PanelSize::XS | PanelSize::S => crate::body(text),
            PanelSize::Custom(height) if height <= 36 => crate::body(text),
            PanelSize::Custom(_) => crate::title4(text),
        }
        .whitespace_nowrap()
    }

    /// Loads the theme the panel asks for and keeps it up to date.
    pub fn init_theme(&self, cx: &mut App) {
        CosmicTheme::set_mode(self.theme_mode(), cx);
        CosmicTheme::follow_changes(cx);
    }

    /// Opens the applet's window in the panel.
    pub fn open<V: Render + 'static>(
        &self,
        app_id: &str,
        cx: &mut App,
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
    ) -> Task<anyhow::Result<WindowHandle<V>>> {
        let bounds = Bounds::new(Point::default(), self.window_size());
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: None,
                is_resizable: false,
                is_movable: false,
                is_minimizable: false,
                window_background: WindowBackgroundAppearance::Transparent,
                app_id: Some(app_id.to_owned()),
                window_decorations: Some(WindowDecorations::Client),
                ..Default::default()
            },
            build,
        )
    }

    /// Where a popup goes: on the side of the applet facing into the screen.
    ///
    /// `anchor_rect` is the part of the applet's window the popup belongs to.
    fn popup_options(
        &self,
        parent: AnyWindowHandle,
        anchor_rect: Bounds<Pixels>,
        grab: bool,
    ) -> PopupOptions {
        let (anchor, gravity, offset) = match self.anchor {
            PanelAnchor::Top => (
                PopupAnchor::Bottom,
                PopupGravity::Bottom,
                point(px(0.0), POPUP_GAP),
            ),
            PanelAnchor::Bottom => (
                PopupAnchor::Top,
                PopupGravity::Top,
                point(px(0.0), -POPUP_GAP),
            ),
            PanelAnchor::Left => (
                PopupAnchor::Right,
                PopupGravity::Right,
                point(POPUP_GAP, px(0.0)),
            ),
            PanelAnchor::Right => (
                PopupAnchor::Left,
                PopupGravity::Left,
                point(-POPUP_GAP, px(0.0)),
            ),
        };
        PopupOptions {
            parent,
            anchor_rect,
            anchor,
            gravity,
            constraint_adjustment: PopupConstraintAdjustment::SLIDE_X
                | PopupConstraintAdjustment::SLIDE_Y
                | PopupConstraintAdjustment::FLIP_X
                | PopupConstraintAdjustment::FLIP_Y,
            offset,
            grab,
        }
    }

    fn open_popup<V: Render + 'static>(
        &self,
        anchor_rect: Bounds<Pixels>,
        initial: Size<Pixels>,
        grab: bool,
        window: &mut Window,
        cx: &mut App,
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
    ) -> Task<anyhow::Result<WindowHandle<V>>> {
        let options = self.popup_options(window.window_handle(), anchor_rect, grab);
        let theme = CosmicTheme::get(cx);
        // A frosted theme's popup colours let the background through, which
        // only reads well if the compositor blurs what is behind them.
        let background = if theme.frosted_applets {
            WindowBackgroundAppearance::Blurred
        } else {
            WindowBackgroundAppearance::Transparent
        };
        let corners = Corners::all(radius(if grab {
            theme.radius_m()
        } else {
            theme.radius_s()
        }));
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Point::default(),
                    initial,
                ))),
                titlebar: None,
                kind: WindowKind::AnchoredPopup(options),
                window_background: background,
                ..Default::default()
            },
            move |window, cx| {
                // The blurred region follows the card's rounded corners.
                window.set_client_corner_radii(corners);
                build(window, cx)
            },
        )
    }

    /// The applet's clickable area, highlighted under the pointer. Open popups
    /// from its `on_mouse_down`, as the compositor only grants a grab while the
    /// button is held.
    pub fn button(&self, id: impl Into<ElementId>, cx: &App) -> Stateful<Div> {
        let theme = CosmicTheme::get(cx);
        let colors = &theme.text_button;
        let (hover, pressed) = (rgba(colors.hover), rgba(colors.pressed));
        let size = self.window_size();
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .min_w(size.width)
            .h(size.height)
            .rounded(radius(theme.radius_xl()))
            .bg(rgba(colors.base))
            .text_color(rgba(theme.background(theme.frosted_applets).on))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .active(move |s| s.bg(pressed))
    }

    /// [`Applet::button`] showing a symbolic icon.
    pub fn icon_button(&self, id: impl Into<ElementId>, path: PathBuf, cx: &App) -> Stateful<Div> {
        let theme = CosmicTheme::get(cx);
        let color = rgba(theme.background(theme.frosted_applets).on);
        self.button(id, cx)
            .child(crate::icon(path, self.icon_size(true), color))
    }

    /// [`Applet::button`] showing a short text.
    pub fn text_button(
        &self,
        id: impl Into<ElementId>,
        text: impl Into<SharedString>,
        cx: &App,
    ) -> Stateful<Div> {
        self.button(id, cx)
            .px(self.padding().0)
            .child(self.text(text))
    }
}

/// Runs `future` on the applet's tokio runtime. zbus and the services built on
/// it need tokio, which GPUI does not run.
pub fn spawn_tokio(future: impl Future<Output = ()> + Send + 'static) {
    static RUNTIME: LazyLock<std::io::Result<tokio::runtime::Runtime>> = LazyLock::new(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
    });
    match RUNTIME.as_ref() {
        Ok(runtime) => {
            runtime.spawn(future);
        }
        Err(error) => log::error!("could not start the tokio runtime: {error}"),
    }
}

/// Starts `command` and forgets about it. Returns whether it started.
pub fn launch(mut command: Command) -> bool {
    match command.spawn() {
        Ok(mut child) => {
            // Wait for it, so that it does not stay behind as a zombie.
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            true
        }
        Err(error) => {
            log::error!("could not start {:?}: {error}", command.get_program());
            false
        }
    }
}

/// [`launch`]es `command` with a token which lets it take the focus. Call it
/// while handling the click, and keep the window open until the task is done.
pub fn launch_activated(mut command: Command, window: &Window, cx: &mut App) -> Task<()> {
    let app_id = command.get_program().to_string_lossy().into_owned();
    let token = activation_token(&app_id, window, cx);
    cx.spawn(async move |_| {
        if let Some(token) = token.await {
            command
                .env("XDG_ACTIVATION_TOKEN", &token)
                .env("DESKTOP_STARTUP_ID", &token);
        }
        launch(command);
    })
}

/// The socket with access to privileged protocols, if the panel handed one
/// over. Only the first call gets it.
pub fn privileged_socket() -> Option<UnixStream> {
    static TAKEN: AtomicBool = AtomicBool::new(false);
    let fd = privileged_socket_fd()?;
    if TAKEN.swap(true, Ordering::Relaxed) {
        return None;
    }
    // SAFETY: the panel opened this descriptor for this process to own, and the
    // flag above makes this the only owner.
    Some(unsafe { UnixStream::from_raw_fd(fd) })
}

fn privileged_socket_fd() -> Option<RawFd> {
    std::env::var("X_PRIVILEGED_WAYLAND_SOCKET")
        .ok()
        .and_then(|fd| fd.parse::<RawFd>().ok())
        .filter(|fd| *fd > 2)
}

/// Reads the configuration of `id` and calls `apply` whenever it changes.
/// Returns what it says now.
pub fn follow_config<C, V>(
    id: &'static str,
    cx: &mut Context<V>,
    apply: impl Fn(&mut V, C, &mut Context<V>) + 'static,
) -> C
where
    C: CosmicConfigEntry + Default + 'static,
    V: 'static,
{
    let load = |store: &Config| C::get_entry(store).unwrap_or_else(|(_, fallback)| fallback);
    let store = match Config::new(id, C::VERSION) {
        Ok(store) => store,
        Err(error) => {
            log::warn!("no configuration for {id}: {error}");
            return C::default();
        }
    };
    let current = load(&store);
    let (sender, mut changes) = mpsc::unbounded();
    match store.watch(move |_, _| {
        sender.unbounded_send(()).ok();
    }) {
        Ok(watcher) => cx
            .spawn(async move |this, cx| {
                let _watcher = watcher;
                while changes.next().await.is_some() {
                    let updated = load(&store);
                    if this
                        .update(cx, |this, cx| apply(this, updated, cx))
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach(),
        Err(error) => log::warn!("not following changes to {id}: {error}"),
    }
    current
}

/// The panel may hand an applet a socket with access to privileged protocols.
/// Programs the applet starts must not inherit it.
fn keep_privileged_socket_private() {
    let Some(fd) = privileged_socket_fd() else {
        return;
    };
    // SAFETY: only the descriptor's flags are changed, and a closed or unknown
    // number makes the call fail without effect.
    let fd = unsafe { std::os::fd::BorrowedFd::borrow_raw(fd) };
    if let Ok(flags) = rustix::io::fcntl_getfd(fd) {
        rustix::io::fcntl_setfd(fd, flags | rustix::io::FdFlags::CLOEXEC).ok();
    }
}

/// An applet's popup: at most one is open at a time.
#[derive(Default)]
pub struct Popup {
    window: Rc<Cell<Option<AnyWindowHandle>>>,
    /// Counts requests, so that a popup which finishes opening after it was
    /// no longer wanted closes again.
    generation: Rc<Cell<u64>>,
}

impl Popup {
    pub fn is_open(&self, cx: &mut App) -> bool {
        // The compositor closes a popup by itself when the user clicks elsewhere.
        self.window
            .get()
            .is_some_and(|window| window.update(cx, |_, _, _| ()).is_ok())
    }

    pub fn close(&self, cx: &mut App) {
        self.generation.set(self.generation.get() + 1);
        if let Some(window) = self.window.take() {
            window
                .update(cx, |_, window, _| window.remove_window())
                .ok();
        }
    }

    /// Opens the popup, or closes it if it is open. Call from the applet
    /// window's mouse down handler.
    pub fn toggle<V: Render + 'static>(
        &self,
        applet: &Applet,
        window: &mut Window,
        cx: &mut App,
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
    ) {
        if self.is_open(cx) {
            self.close(cx);
        } else {
            let whole = Bounds::new(Point::default(), window.viewport_size());
            self.open_at(applet, whole, window, cx, build);
        }
    }

    /// Opens the popup next to `anchor_rect`, a part of the applet's window,
    /// replacing one which is open. Call from a mouse down handler.
    pub fn open_at<V: Render + 'static>(
        &self,
        applet: &Applet,
        anchor_rect: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
    ) {
        self.open(applet, anchor_rect, true, window, cx, build);
    }

    fn open<V: Render + 'static>(
        &self,
        applet: &Applet,
        anchor_rect: Bounds<Pixels>,
        grab: bool,
        window: &mut Window,
        cx: &mut App,
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
    ) {
        // The size before the content is first measured.
        let initial = if grab {
            size(POPUP_WIDTH, px(100.0))
        } else {
            size(px(100.0), px(30.0))
        };
        self.close(cx);
        let generation = self.generation.get();
        let opening = applet.open_popup(anchor_rect, initial, grab, window, cx, build);
        let (slot, current) = (self.window.clone(), self.generation.clone());
        cx.spawn(async move |cx| match opening.await {
            Ok(popup) => {
                if current.get() == generation {
                    slot.set(Some(popup.into()));
                } else {
                    popup.update(cx, |_, window, _| window.remove_window()).ok();
                }
            }
            Err(error) => log::error!("could not open the popup: {error:#}"),
        })
        .detach();
    }
}

/// The label shown next to an applet while the pointer rests on it.
#[derive(Default)]
pub struct Tooltip {
    popup: Rc<Popup>,
    waiting: Option<Task<()>>,
}

struct TooltipView(SharedString);

impl Render for TooltipView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A tooltip must not take the pointer from what it describes.
        window.set_input_region(Some(&[]));
        let theme = CosmicTheme::get(cx);
        let layer = theme.background(theme.frosted_applets);
        autosize(
            div()
                .p_1()
                .rounded(radius(theme.radius_s()))
                .bg(rgba(layer.base))
                .text_color(rgba(layer.on))
                .font_family(CosmicTheme::font_family(cx))
                .text_size(px(14.0))
                .whitespace_nowrap()
                .child(self.0.clone()),
        )
    }
}

impl Tooltip {
    /// Call from the applet's `on_hover`.
    pub fn hover<T: 'static>(
        &mut self,
        hovered: bool,
        applet: &Applet,
        text: SharedString,
        window: &mut Window,
        cx: &mut Context<T>,
    ) {
        let whole = Bounds::new(Point::default(), window.viewport_size());
        self.hover_at(hovered, applet, text, whole, window, cx);
    }

    /// [`Self::hover`] for a label which belongs to `anchor_rect`, a part of
    /// the applet's window.
    pub fn hover_at<T: 'static>(
        &mut self,
        hovered: bool,
        applet: &Applet,
        text: SharedString,
        anchor_rect: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<T>,
    ) {
        if !hovered {
            self.hide(cx);
            return;
        }
        let applet = applet.clone();
        let popup = self.popup.clone();
        let handle = window.window_handle();
        self.waiting = Some(cx.spawn(async move |_, cx| {
            cx.background_executor().timer(TOOLTIP_DELAY).await;
            handle
                .update(cx, |_, window, cx| {
                    popup.open(&applet, anchor_rect, false, window, cx, move |_, cx| {
                        cx.new(|_| TooltipView(text))
                    });
                })
                .ok();
        }));
    }

    pub fn hide(&mut self, cx: &mut App) {
        self.waiting = None;
        self.popup.close(cx);
    }
}

/// Keeps the window as large as `content` wants to be.
pub fn autosize(content: impl IntoElement) -> AnyElement {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_start()
        .on_children_prepainted(|children, window, _| {
            let Some(bounds) = children.first() else {
                return;
            };
            let wanted = size(
                px(f32::from(bounds.size.width).ceil().max(1.0)),
                px(f32::from(bounds.size.height).ceil().max(1.0)),
            );
            if wanted != window.viewport_size() {
                window.on_next_frame(move |window, _| window.resize(wanted));
            }
        })
        .child(div().flex_shrink_0().child(content))
        .into_any_element()
}

/// The panel around a popup's content, [`POPUP_WIDTH`] wide and as tall as
/// the content needs.
pub fn popup_container(content: impl IntoElement, cx: &App) -> AnyElement {
    autosize(popup_frame(cx).w(POPUP_WIDTH).child(content))
}

/// The background and border of a popup, as wide as what is put in it. Wrap it
/// in [`autosize`].
pub fn popup_frame(cx: &App) -> Div {
    let theme = CosmicTheme::get(cx);
    let layer = theme.background(theme.frosted_applets);
    div()
        .flex()
        .flex_col()
        .py(px(theme.space_xxs().into()))
        .rounded(radius(theme.radius_m()))
        .border_1()
        .border_color(rgba(layer.divider))
        .bg(rgba(layer.base))
        .text_color(rgba(layer.on))
        .font_family(CosmicTheme::font_family(cx))
        .text_size(px(14.0))
}

/// A full-width row of a popup that can be clicked.
pub fn menu_button(id: impl Into<ElementId>, cx: &App) -> Stateful<Div> {
    let theme = CosmicTheme::get(cx);
    let colors = &theme.background(theme.frosted_applets).component;
    let (hover, pressed) = (rgba(colors.hover), rgba(colors.pressed));
    menu_row(cx)
        .id(id)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .active(move |s| s.bg(pressed))
}

/// A row of a popup with the same spacing as [`menu_button`].
pub fn menu_row(cx: &App) -> Div {
    let theme = CosmicTheme::get(cx);
    div()
        .flex()
        .items_center()
        .gap(px(theme.space_xs().into()))
        .w_full()
        .px(px(theme.space_m().into()))
        .py(px(theme.space_xxs().into()))
}

/// The line between groups of rows.
pub fn menu_divider(cx: &App) -> Div {
    let theme = CosmicTheme::get(cx);
    div()
        .px(px(theme.space_s().into()))
        .py(px(theme.space_xxs().into()))
        .child(
            div()
                .h(px(1.0))
                .w_full()
                .bg(rgba(theme.background(theme.frosted_applets).divider)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn applet(vars: &[(&str, &str)]) -> Applet {
        Applet::from_vars(|name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        })
    }

    #[test]
    fn reads_what_the_panel_says() {
        let applet = applet(&[
            ("COSMIC_PANEL_SIZE", "L"),
            ("COSMIC_PANEL_ANCHOR", "Left"),
            ("COSMIC_PANEL_BACKGROUND", "Light"),
            ("COSMIC_PANEL_NAME", "Dock"),
        ]);
        assert!(matches!(applet.size, PanelSize::L));
        assert!(!applet.is_horizontal());
        assert_eq!(applet.theme_mode(), Mode::Light);
        assert_eq!(applet.panel_name, "Dock");
    }

    #[test]
    fn missing_or_garbled_values_take_the_defaults() {
        let applet = applet(&[("COSMIC_PANEL_SIZE", "enormous")]);
        assert!(matches!(applet.size, PanelSize::S));
        assert!(applet.is_horizontal());
        assert_eq!(applet.spacing, 4);
        assert_eq!(applet.theme_mode(), Mode::System);
    }

    #[test]
    fn a_vertical_panel_swaps_the_padding() {
        let top = applet(&[("COSMIC_PANEL_ANCHOR", "Top")]).window_size();
        let left = applet(&[("COSMIC_PANEL_ANCHOR", "Left")]).window_size();
        assert_eq!((top.width, top.height), (left.height, left.width));
    }
}
