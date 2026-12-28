// SPDX-License-Identifier: MPL-2.0

//! Tokens which let a program that an applet starts take the focus.
//!
//! The panel an applet draws on does not hand them out, so GPUI gets none for an
//! applet's window. They come from the compositor itself, over a connection of
//! their own to `WAYLAND_DISPLAY`, which the applet inherits from the panel.

use std::os::unix::net::UnixStream;
use std::path::PathBuf;

use futures::channel::oneshot;
use gpui::{App, Task, Window};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_registry, wl_seat::WlSeat},
};
use wayland_protocols::xdg::activation::v1::client::{
    xdg_activation_token_v1::{self, XdgActivationTokenV1},
    xdg_activation_v1::XdgActivationV1,
};

#[derive(Default)]
struct Request {
    token: Option<String>,
}

delegate_noop!(Request: ignore WlSeat);
delegate_noop!(Request: XdgActivationV1);

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Request {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<XdgActivationTokenV1, ()> for Request {
    fn event(
        this: &mut Self,
        _: &XdgActivationTokenV1,
        event: xdg_activation_token_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_activation_token_v1::Event::Done { token } = event {
            this.token = Some(token);
        }
    }
}

/// Never `WAYLAND_SOCKET`, which is the applet's own connection to the panel.
fn compositor_socket() -> Option<PathBuf> {
    let display = PathBuf::from(std::env::var_os("WAYLAND_DISPLAY")?);
    if display.is_absolute() {
        Some(display)
    } else {
        Some(PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join(display))
    }
}

fn request(app_id: String) -> anyhow::Result<Option<String>> {
    let Some(path) = compositor_socket() else {
        return Ok(None);
    };
    let connection = Connection::from_socket(UnixStream::connect(path)?)?;
    let (globals, mut queue) = registry_queue_init::<Request>(&connection)?;
    let handle = queue.handle();
    let activation: XdgActivationV1 = globals.bind(&handle, 1..=1, ())?;
    let seat: WlSeat = globals.bind(&handle, 1..=1, ())?;
    let token = activation.get_activation_token(&handle, ());
    token.set_app_id(app_id);
    // This connection sees no input, so there is no serial to give.
    token.set_serial(0, &seat);
    token.commit();
    let mut request = Request::default();
    queue.roundtrip(&mut request)?;
    token.destroy();
    Ok(request.token)
}

/// A token for `app_id`, if the compositor gives one. Call while handling the
/// click, and keep `window` open until the task is done.
pub fn activation_token(app_id: &str, window: &Window, cx: &mut App) -> Task<Option<String>> {
    let own = window.request_activation_token();
    let app_id = app_id.to_owned();
    cx.spawn(async move |_| {
        if let Some(own) = own
            && let Ok(token) = own.await
        {
            return Some(token);
        }
        let (sender, receiver) = oneshot::channel();
        // A compositor which does not answer must not stall the applet.
        std::thread::spawn(move || {
            sender.send(request(app_id)).ok();
        });
        match receiver.await {
            Ok(Ok(token)) => token,
            Ok(Err(error)) => {
                log::warn!("no activation token: {error:#}");
                None
            }
            Err(_) => None,
        }
    })
}
