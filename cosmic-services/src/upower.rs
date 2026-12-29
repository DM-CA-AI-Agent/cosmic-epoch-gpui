// SPDX-License-Identifier: MPL-2.0

//! The battery, as UPower reports it.

use std::time::Duration;

use futures::{FutureExt, Stream, StreamExt, stream};

/// What UPower says about the battery.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Battery {
    /// There is no battery which powers this computer.
    Absent,
    Present {
        on_battery: bool,
        /// From 0 to 100.
        percent: f64,
        /// Zero when UPower cannot tell.
        time_to_empty: Duration,
    },
}

#[zbus::proxy(
    default_service = "org.freedesktop.UPower",
    interface = "org.freedesktop.UPower",
    default_path = "/org/freedesktop/UPower"
)]
trait UPower {
    fn enumerate_devices(&self) -> zbus::Result<Vec<zbus::OwnedObjectPath>>;
    fn get_display_device(&self) -> zbus::Result<zbus::OwnedObjectPath>;
    #[zbus(property)]
    fn on_battery(&self) -> zbus::Result<bool>;
}

#[zbus::proxy(
    default_service = "org.freedesktop.UPower",
    interface = "org.freedesktop.UPower.Device"
)]
trait Device {
    #[zbus(property, name = "Type")]
    fn kind(&self) -> zbus::Result<u32>;
    #[zbus(property)]
    fn power_supply(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn percentage(&self) -> zbus::Result<f64>;
    #[zbus(property)]
    fn time_to_empty(&self) -> zbus::Result<i64>;
}

/// `UP_DEVICE_KIND_BATTERY`.
const BATTERY: u32 = 2;

async fn events() -> zbus::Result<impl Stream<Item = Battery> + Send> {
    let connection = zbus::Connection::system().await?;
    let upower = UPowerProxy::new(&connection).await?;

    let mut present = false;
    for path in upower.enumerate_devices().await? {
        let device = DeviceProxy::builder(&connection).path(path).build().await?;
        if device.kind().await.ok() == Some(BATTERY)
            && device.power_supply().await.unwrap_or_default()
        {
            present = true;
            break;
        }
    }
    if !present {
        return Ok(stream::iter([Battery::Absent]).boxed());
    }

    let path = upower.get_display_device().await?;
    let device = DeviceProxy::builder(&connection).path(path).build().await?;
    // Each of these yields the value now and then every change.
    let changes = stream::select_all([
        upower
            .receive_on_battery_changed()
            .await
            .map(|_| ())
            .boxed(),
        device
            .receive_percentage_changed()
            .await
            .map(|_| ())
            .boxed(),
        device
            .receive_time_to_empty_changed()
            .await
            .map(|_| ())
            .boxed(),
    ]);
    Ok(changes
        .map(move |()| Battery::Present {
            on_battery: upower
                .cached_on_battery()
                .ok()
                .flatten()
                .unwrap_or_default(),
            percent: device
                .cached_percentage()
                .ok()
                .flatten()
                .unwrap_or_default(),
            time_to_empty: Duration::from_secs(
                device
                    .cached_time_to_empty()
                    .ok()
                    .flatten()
                    .and_then(|seconds| u64::try_from(seconds).ok())
                    .unwrap_or_default(),
            ),
        })
        .boxed())
}

/// The battery now, then changes. Silent if UPower cannot be reached.
pub fn battery() -> impl Stream<Item = Battery> + Send {
    events()
        .map(|result| match result {
            Ok(events) => events.boxed(),
            Err(error) => {
                log::warn!("cannot watch the battery: {error}");
                stream::pending().boxed()
            }
        })
        .flatten_stream()
}
