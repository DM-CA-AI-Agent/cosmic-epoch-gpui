// SPDX-License-Identifier: MPL-2.0

//! Needs a session bus: `dbus-run-session -- cargo test --features single-instance`.

#![cfg(feature = "single-instance")]

use cosmic_gpui::{Activation, Instance, single_instance};
use futures::StreamExt;

#[test]
fn a_second_launch_is_forwarded_to_the_first() {
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
        eprintln!("skipped: no session bus");
        return;
    }
    futures::executor::block_on(async {
        let id = "ca.example.CosmicGpuiTest";
        let Ok(Instance::Primary(_connection, mut activations)) = single_instance(id, None).await
        else {
            panic!("the first launch should become the instance");
        };
        assert!(matches!(
            single_instance(id, None).await,
            Ok(Instance::Forwarded)
        ));
        assert!(matches!(
            activations.next().await,
            Some(Activation::Activate { .. })
        ));
        assert!(matches!(
            single_instance(id, Some("alt-tab")).await,
            Ok(Instance::Forwarded)
        ));
        let Some(Activation::Action { action, .. }) = activations.next().await else {
            panic!("expected an action");
        };
        assert_eq!(action, "alt-tab");
    });
}
