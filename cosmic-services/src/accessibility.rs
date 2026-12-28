// Copyright 2023 System76 <info@system76.com>
// SPDX-License-Identifier: MPL-2.0

//! Accessibility settings: the screen reader, over D-Bus, and the magnifier and
//! screen filters, over the compositor's protocol. Follows the
//! `a11y-manager` and `accessibility` subscriptions of cosmic-settings
//! (MPL-2.0), without their UI toolkit.

use a11y_zbus::StatusProxy;
use cctk::cosmic_protocols::a11y::v1::client::cosmic_a11y_manager_v1::{self, ActiveState};
use cctk::sctk::reexports::calloop::{self, LoopSignal, channel};
use cctk::sctk::reexports::calloop_wayland_source::WaylandSource;
use cctk::sctk::reexports::client::globals::{GlobalListContents, registry_queue_init};
use cctk::sctk::reexports::client::protocol::wl_registry;
use cctk::sctk::reexports::client::{ConnectError, Connection, Dispatch, Proxy, WEnum};
use cctk::sctk::registry::RegistryState;
use futures::{StreamExt, channel::mpsc, future};

/// Reports whether the screen reader is on, now and after every change, and
/// turns it on or off as `requests` ask. Runs on tokio until the receiver of
/// `states` or the sender of `requests` is gone.
pub async fn screen_reader(
    states: mpsc::UnboundedSender<bool>,
    mut requests: mpsc::UnboundedReceiver<bool>,
) -> zbus::Result<()> {
    let connection = zbus::Connection::session().await?;
    let status = StatusProxy::new(&connection).await?;
    let mut changes = status.receive_screen_reader_enabled_changed().await;
    let enabled = status.screen_reader_enabled().await.unwrap_or(false);
    if states.unbounded_send(enabled).is_err() {
        return Ok(());
    }

    let follow = std::pin::pin!(async {
        while let Some(change) = changes.next().await {
            if let Ok(enabled) = change.get().await
                && states.unbounded_send(enabled).is_err()
            {
                break;
            }
        }
    });
    let obey = std::pin::pin!(async {
        while let Some(enabled) = requests.next().await {
            if enabled && let Err(error) = status.set_is_enabled(true).await {
                log::warn!("could not enable accessibility: {error}");
            }
            if let Err(error) = status.set_screen_reader_enabled(enabled).await {
                log::warn!("could not switch the screen reader: {error}");
            }
        }
    });
    future::select(follow, obey).await;
    Ok(())
}

#[derive(Debug, Clone, Copy)]
pub enum AccessibilityEvent {
    Bound(u32),
    Magnifier(bool),
    ScreenFilter {
        inverted: bool,
        filter: Option<ColorFilter>,
    },
    Closed,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum ColorFilter {
    Greyscale,
    Deuteranopia,
    Protanopia,
    Tritanopia,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Copy)]
pub enum AccessibilityRequest {
    Magnifier(bool),
    ScreenFilter {
        inverted: bool,
        filter: Option<ColorFilter>,
    },
}

pub type Sender = calloop::channel::Sender<AccessibilityRequest>;

/// Follows the compositor's magnifier and screen filters on a thread of its
/// own. Call once the UI toolkit has connected: a connection made from the
/// environment takes `WAYLAND_SOCKET` for itself.
pub fn compositor(
    min_version: u32,
) -> Result<(Sender, mpsc::UnboundedReceiver<AccessibilityEvent>), ConnectError> {
    let (event_tx, events) = mpsc::unbounded();
    let (request_tx, request_rx) = channel::channel();
    let conn = Connection::connect_to_env()?;

    std::thread::spawn(move || {
        if let Err(error) = wayland_thread(conn, event_tx.clone(), request_rx, min_version) {
            log::warn!("the accessibility protocol thread stopped: {error}");
        }
        let _ = event_tx.unbounded_send(AccessibilityEvent::Closed);
    });

    Ok((request_tx, events))
}

fn wayland_thread(
    conn: Connection,
    tx: mpsc::UnboundedSender<AccessibilityEvent>,
    rx: channel::Channel<AccessibilityRequest>,
    a11y_manager_min: u32,
) -> Result<(), Box<dyn std::error::Error>> {
    struct State {
        loop_signal: LoopSignal,
        tx: mpsc::UnboundedSender<AccessibilityEvent>,
        global: cosmic_a11y_manager_v1::CosmicA11yManagerV1,

        magnifier: bool,
        screen_inverted: bool,
        screen_filter: Option<ColorFilter>,
    }

    impl Dispatch<cosmic_a11y_manager_v1::CosmicA11yManagerV1, ()> for State {
        fn event(
            state: &mut Self,
            _proxy: &cosmic_a11y_manager_v1::CosmicA11yManagerV1,
            event: <cosmic_a11y_manager_v1::CosmicA11yManagerV1 as Proxy>::Event,
            _data: &(),
            _conn: &Connection,
            _qhandle: &cctk::sctk::reexports::client::QueueHandle<Self>,
        ) {
            match event {
                cosmic_a11y_manager_v1::Event::Magnifier { active } => {
                    let magnifier = active
                        .into_result()
                        .unwrap_or(cosmic_a11y_manager_v1::ActiveState::Disabled)
                        == cosmic_a11y_manager_v1::ActiveState::Enabled;
                    if magnifier != state.magnifier {
                        if state
                            .tx
                            .unbounded_send(AccessibilityEvent::Magnifier(magnifier))
                            .is_err()
                        {
                            state.loop_signal.stop();
                            state.loop_signal.wakeup();
                        };
                        state.magnifier = magnifier;
                    }
                }
                cosmic_a11y_manager_v1::Event::ScreenFilter { inverted, filter } => {
                    let inverted = inverted
                        .into_result()
                        .unwrap_or(cosmic_a11y_manager_v1::ActiveState::Disabled)
                        == cosmic_a11y_manager_v1::ActiveState::Enabled;
                    let filter = match filter {
                        WEnum::Value(cosmic_a11y_manager_v1::Filter::Disabled) => None,
                        WEnum::Value(cosmic_a11y_manager_v1::Filter::Greyscale) => {
                            Some(ColorFilter::Greyscale)
                        }
                        WEnum::Value(cosmic_a11y_manager_v1::Filter::DaltonizeProtanopia) => {
                            Some(ColorFilter::Protanopia)
                        }
                        WEnum::Value(cosmic_a11y_manager_v1::Filter::DaltonizeDeuteranopia) => {
                            Some(ColorFilter::Deuteranopia)
                        }
                        WEnum::Value(cosmic_a11y_manager_v1::Filter::DaltonizeTritanopia) => {
                            Some(ColorFilter::Tritanopia)
                        }
                        WEnum::Value(_) | WEnum::Unknown(_) => Some(ColorFilter::Unknown),
                    };

                    if inverted != state.screen_inverted || filter != state.screen_filter {
                        if state
                            .tx
                            .unbounded_send(AccessibilityEvent::ScreenFilter { inverted, filter })
                            .is_err()
                        {
                            state.loop_signal.stop();
                            state.loop_signal.wakeup();
                        };
                        state.screen_inverted = inverted;
                        state.screen_filter = filter;
                    }
                }
                cosmic_a11y_manager_v1::Event::ScreenFilter2 {
                    inverted,
                    filter,
                    filter_state,
                } => {
                    let inverted = inverted
                        .into_result()
                        .unwrap_or(cosmic_a11y_manager_v1::ActiveState::Disabled)
                        == cosmic_a11y_manager_v1::ActiveState::Enabled;
                    let filter = if matches!(filter_state, WEnum::Value(ActiveState::Enabled)) {
                        match filter {
                            WEnum::Value(cosmic_a11y_manager_v1::Filter::Disabled) => {
                                Some(ColorFilter::Unknown)
                            }
                            WEnum::Value(cosmic_a11y_manager_v1::Filter::Greyscale) => {
                                Some(ColorFilter::Greyscale)
                            }
                            WEnum::Value(cosmic_a11y_manager_v1::Filter::DaltonizeProtanopia) => {
                                Some(ColorFilter::Protanopia)
                            }
                            WEnum::Value(cosmic_a11y_manager_v1::Filter::DaltonizeDeuteranopia) => {
                                Some(ColorFilter::Deuteranopia)
                            }
                            WEnum::Value(cosmic_a11y_manager_v1::Filter::DaltonizeTritanopia) => {
                                Some(ColorFilter::Tritanopia)
                            }
                            WEnum::Value(_) | WEnum::Unknown(_) => Some(ColorFilter::Unknown),
                        }
                    } else {
                        None
                    };

                    if inverted != state.screen_inverted || filter != state.screen_filter {
                        if state
                            .tx
                            .unbounded_send(AccessibilityEvent::ScreenFilter { inverted, filter })
                            .is_err()
                        {
                            state.loop_signal.stop();
                            state.loop_signal.wakeup();
                        };
                        state.screen_inverted = inverted;
                        state.screen_filter = filter;
                    }
                }
                _ => {}
            }
        }
    }
    impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
        fn event(
            _state: &mut Self,
            _proxy: &wl_registry::WlRegistry,
            _event: <wl_registry::WlRegistry as Proxy>::Event,
            _data: &GlobalListContents,
            _conn: &Connection,
            _qhandle: &cctk::sctk::reexports::client::QueueHandle<Self>,
        ) {
            // We don't care about any dynamic globals
        }
    }

    let mut event_loop = calloop::EventLoop::<State>::try_new()?;

    let loop_handle = event_loop.handle();
    let (globals, event_queue) = registry_queue_init(&conn)?;
    let qhandle = event_queue.handle();

    WaylandSource::new(conn, event_queue)
        .insert(loop_handle.clone())
        .map_err(|err| err.error)?;

    let registry_state = RegistryState::new(&globals);
    let Ok(global) = registry_state.bind_one::<cosmic_a11y_manager_v1::CosmicA11yManagerV1, _, _>(
        &qhandle,
        a11y_manager_min..=3,
        (),
    ) else {
        return Ok(());
    };

    let _ = tx.unbounded_send(AccessibilityEvent::Bound(global.version()));

    loop_handle
        .insert_source(rx, |request, _, state| match request {
            channel::Event::Msg(AccessibilityRequest::Magnifier(val)) => {
                state.global.set_magnifier(if val {
                    cosmic_a11y_manager_v1::ActiveState::Enabled
                } else {
                    cosmic_a11y_manager_v1::ActiveState::Disabled
                });
            }
            channel::Event::Msg(AccessibilityRequest::ScreenFilter { inverted, filter }) => {
                let mut filter_state = ActiveState::Enabled;
                let filter = match filter {
                    None => {
                        if state.global.version() < 3 {
                            cosmic_a11y_manager_v1::Filter::Disabled
                        } else {
                            filter_state = ActiveState::Disabled;
                            cosmic_a11y_manager_v1::Filter::Unknown
                        }
                    }
                    Some(ColorFilter::Greyscale) => cosmic_a11y_manager_v1::Filter::Greyscale,
                    Some(ColorFilter::Protanopia) => {
                        cosmic_a11y_manager_v1::Filter::DaltonizeProtanopia
                    }
                    Some(ColorFilter::Deuteranopia) => {
                        cosmic_a11y_manager_v1::Filter::DaltonizeDeuteranopia
                    }
                    Some(ColorFilter::Tritanopia) => {
                        cosmic_a11y_manager_v1::Filter::DaltonizeTritanopia
                    }
                    Some(ColorFilter::Unknown) => cosmic_a11y_manager_v1::Filter::Unknown,
                };
                if state.global.version() < 3 {
                    state.global.set_screen_filter(
                        if inverted {
                            cosmic_a11y_manager_v1::ActiveState::Enabled
                        } else {
                            cosmic_a11y_manager_v1::ActiveState::Disabled
                        },
                        filter,
                    );
                } else {
                    state.global.set_screen_filter2(
                        if inverted {
                            cosmic_a11y_manager_v1::ActiveState::Enabled
                        } else {
                            cosmic_a11y_manager_v1::ActiveState::Disabled
                        },
                        filter,
                        filter_state,
                    );
                }
            }
            channel::Event::Closed => {
                state.loop_signal.stop();
                state.loop_signal.wakeup();
            }
        })
        .map_err(|err| err.error)?;

    let mut state = State {
        loop_signal: event_loop.get_signal(),
        tx,
        global,

        magnifier: false,
        screen_inverted: false,
        screen_filter: None,
    };

    event_loop.run(None, &mut state, |_| {})?;
    Ok(())
}
