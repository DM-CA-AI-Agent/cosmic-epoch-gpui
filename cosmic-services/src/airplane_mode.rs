// Copyright 2024 System76 <info@system76.com>
// SPDX-License-Identifier: MPL-2.0

//! Airplane mode, read from the kernel's rfkill device.

use std::collections::HashMap;
use std::fs::File;
use std::io;
use std::os::unix::fs::OpenOptionsExt;

use futures::{Stream, StreamExt, future};
use tokio::io::unix::AsyncFd;

// From /usr/include/linux/rfkill.h.
const OP_ADD: u8 = 0;
const OP_DEL: u8 = 1;
const OP_CHANGE: u8 = 2;
/// Size of `struct rfkill_event`: index (u32), type, operation, soft, hard.
const EVENT_SIZE: usize = 8;

/// Whether each radio is blocked, by its index.
#[derive(Default)]
struct Radios(HashMap<u32, bool>);

impl Radios {
    fn apply(&mut self, event: [u8; EVENT_SIZE]) {
        let [a, b, c, d, _kind, operation, soft, hard] = event;
        let index = u32::from_ne_bytes([a, b, c, d]);
        match operation {
            OP_ADD | OP_CHANGE => {
                self.0.insert(index, soft != 0 || hard != 0);
            }
            OP_DEL => {
                self.0.remove(&index);
            }
            _ => {}
        }
    }

    /// Airplane mode is on when there are radios and every one is blocked.
    fn all_blocked(&self) -> bool {
        !self.0.is_empty() && self.0.values().all(|blocked| *blocked)
    }
}

fn open() -> io::Result<AsyncFd<File>> {
    let file = File::options()
        .read(true)
        .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32)
        .open("/dev/rfkill")?;
    // SAFETY: the `AsyncFd` owns the file, so the descriptor stays open and
    // names the same file for as long as it is registered.
    Ok(unsafe { AsyncFd::register(file) }?)
}

async fn next(file: &AsyncFd<File>, radios: &mut Radios) -> io::Result<()> {
    let mut guard = file.readable().await?;
    // Take every waiting event before reporting, so that a switch which blocks
    // several radios is seen as one change.
    loop {
        let mut event = [0; EVENT_SIZE];
        match rustix::io::read(guard.get_inner(), &mut event) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(_) => radios.apply(event),
            Err(rustix::io::Errno::WOULDBLOCK) => break,
            Err(error) => return Err(error.into()),
        }
    }
    guard.clear_ready();
    Ok(())
}

/// Whether airplane mode is on: the state now, then after each change to any
/// radio. Yields nothing if rfkill cannot be read.
pub fn airplane_mode() -> impl Stream<Item = bool> + Send {
    let file = open()
        .inspect_err(|error| log::error!("cannot watch rfkill: {error}"))
        .ok();
    futures::stream::unfold((file, Radios::default()), |(file, mut radios)| async move {
        let Some(file) = file else {
            return future::pending().await;
        };
        if let Err(error) = next(&file, &mut radios).await {
            log::error!("cannot read rfkill: {error}");
            return None;
        }
        Some((radios.all_blocked(), (Some(file), radios)))
    })
    .boxed()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(index: u32, operation: u8, soft: u8, hard: u8) -> [u8; EVENT_SIZE] {
        let [a, b, c, d] = index.to_ne_bytes();
        [a, b, c, d, 1, operation, soft, hard]
    }

    #[test]
    fn airplane_mode_means_every_radio_is_blocked() {
        let mut radios = Radios::default();
        assert!(!radios.all_blocked(), "no radios is not airplane mode");
        radios.apply(event(0, OP_ADD, 1, 0));
        radios.apply(event(1, OP_ADD, 0, 0));
        assert!(!radios.all_blocked());
        radios.apply(event(1, OP_CHANGE, 0, 1));
        assert!(radios.all_blocked());
        radios.apply(event(2, OP_ADD, 0, 0));
        assert!(!radios.all_blocked());
        radios.apply(event(2, OP_DEL, 0, 0));
        assert!(radios.all_blocked());
    }
}
