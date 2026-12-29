// Copyright 2024 System76 <info@system76.com>
// SPDX-License-Identifier: MPL-2.0

//! Screen and keyboard backlight levels.

use futures::{FutureExt, Stream, StreamExt, future, stream};

/// A backlight reading, in the device's own steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brightness {
    /// The highest level the device has.
    Max(i32),
    /// The level it is at.
    Level(i32),
}

#[zbus::proxy(
    default_service = "com.system76.CosmicSettingsDaemon",
    interface = "com.system76.CosmicSettingsDaemon",
    default_path = "/com/system76/CosmicSettingsDaemon"
)]
trait SettingsDaemon {
    #[zbus(property)]
    fn display_brightness(&self) -> zbus::Result<i32>;
    #[zbus(property)]
    fn max_display_brightness(&self) -> zbus::Result<i32>;
    #[zbus(property)]
    fn set_display_brightness(&self, value: i32) -> zbus::Result<()>;
}

#[zbus::proxy(
    default_service = "org.freedesktop.UPower",
    interface = "org.freedesktop.UPower.KbdBacklight",
    default_path = "/org/freedesktop/UPower/KbdBacklight"
)]
trait KbdBacklight {
    fn get_brightness(&self) -> zbus::Result<i32>;
    fn get_max_brightness(&self) -> zbus::Result<i32>;
    fn set_brightness(&self, value: i32) -> zbus::Result<()>;
    #[zbus(signal)]
    fn brightness_changed(&self, value: i32) -> zbus::Result<()>;
}

/// Sets the screen backlight, over the session bus.
pub async fn set_display_brightness(connection: &zbus::Connection, level: i32) -> zbus::Result<()> {
    SettingsDaemonProxy::new(connection)
        .await?
        .set_display_brightness(level)
        .await
}

/// Sets the keyboard backlight, over the system bus.
pub async fn set_keyboard_brightness(
    connection: &zbus::Connection,
    level: i32,
) -> zbus::Result<()> {
    KbdBacklightProxy::new(connection)
        .await?
        .set_brightness(level)
        .await
}

/// The keyboard backlight's level now, over the system bus. UPower only
/// signals changes made with the hardware keys.
pub async fn keyboard_level(connection: &zbus::Connection) -> zbus::Result<i32> {
    KbdBacklightProxy::new(connection)
        .await?
        .get_brightness()
        .await
}

/// Waits until something owns `name`, so that a watch started before its
/// service does not miss it.
async fn wait_for(connection: &zbus::Connection, name: &'static str) -> zbus::Result<()> {
    let dbus = zbus::fdo::DBusProxy::new(connection).await?;
    let name = zbus::names::BusName::try_from(name)?;
    // Listen before asking, so the service cannot appear in between.
    let mut changes = dbus.receive_name_owner_changed().await?;
    if dbus.name_has_owner(name.clone()).await? {
        return Ok(());
    }
    while let Some(change) = changes.next().await {
        let args = change.args()?;
        if args.name == name && args.new_owner.is_some() {
            break;
        }
    }
    Ok(())
}

async fn display_events(
    connection: zbus::Connection,
) -> zbus::Result<impl Stream<Item = Brightness> + Send> {
    wait_for(&connection, "com.system76.CosmicSettingsDaemon").await?;
    let daemon = SettingsDaemonProxy::new(&connection).await?;
    // Subscribe before reading, so no change falls between the two.
    let max = daemon.receive_max_display_brightness_changed().await;
    let level = daemon.receive_display_brightness_changed().await;

    let mut now = Vec::new();
    if let Ok(value) = daemon.max_display_brightness().await {
        now.push(Brightness::Max(value));
    }
    if let Ok(value) = daemon.display_brightness().await {
        now.push(Brightness::Level(value));
    }
    Ok(stream::iter(now).chain(stream::select(
        max.filter_map(|change| async move { change.get().await.ok().map(Brightness::Max) })
            .boxed(),
        level
            .filter_map(|change| async move { change.get().await.ok().map(Brightness::Level) })
            .boxed(),
    )))
}

/// The screen backlight, over the session bus: the levels now, then changes.
pub fn display_brightness(connection: zbus::Connection) -> impl Stream<Item = Brightness> + Send {
    log_errors("screen brightness", display_events(connection))
}

async fn keyboard_events() -> zbus::Result<impl Stream<Item = Brightness> + Send> {
    let connection = zbus::Connection::system().await?;
    let backlight = KbdBacklightProxy::new(&connection).await?;
    let changes = backlight.receive_brightness_changed().await?;
    let now = [
        Brightness::Max(backlight.get_max_brightness().await?),
        Brightness::Level(backlight.get_brightness().await?),
    ];
    Ok(stream::iter(now).chain(changes.filter_map(|change| {
        future::ready(
            change
                .args()
                .ok()
                .map(|args| Brightness::Level(*args.value())),
        )
    })))
}

/// The keyboard backlight, from UPower: the levels now, then changes.
pub fn keyboard_brightness() -> impl Stream<Item = Brightness> + Send {
    log_errors("keyboard brightness", keyboard_events())
}

/// A stream which, if it cannot be set up, says so and stays silent.
fn log_errors<S: Stream<Item = Brightness> + Send + 'static>(
    what: &'static str,
    events: impl Future<Output = zbus::Result<S>> + Send,
) -> impl Stream<Item = Brightness> + Send {
    events
        .map(move |result| match result {
            Ok(events) => events.boxed(),
            Err(error) => {
                log::warn!("cannot watch {what}: {error}");
                stream::pending().boxed()
            }
        })
        .flatten_stream()
}
