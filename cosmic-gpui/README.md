# cosmic-gpui

COSMIC's theme and widgets, drawn with [GPUI](https://github.com/DM-CA-AI-Agent/gpui).
It is the base for replacing libcosmic's iced widgets across the desktop.

```sh
cargo test
cargo run --example monitor_dashboard   # needs a Wayland or X11 session
```

The theme comes from the `cosmic-theme` and `cosmic-config` crates, so users' existing
settings apply. Those two crates still depend on small iced crates (`iced_core`,
`iced_futures`); removing that is part of the final cleanup.

Covered so far: theme (with live reload), text styles, cards, buttons, navigation,
progress bars, graphs, sortable and selectable tables, and a single-line text
input with cursor, selection, clipboard, input method support and a password
mode. Not yet covered: menus, dropdowns, dialogs and multi-line text editing.

Password fields are drawn as bullets, cannot be copied and are wiped when
cleared. GPUI does not yet tell the Wayland input method that a field holds a
password, so an input method may still learn what is typed into one. That needs
a change in GPUI before the greeter or lock screen ships.
