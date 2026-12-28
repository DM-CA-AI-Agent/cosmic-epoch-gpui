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
progress bars, graphs, sortable and selectable tables, and a basic search box. Not
yet covered: menus, dropdowns, dialogs and full text editing (cursor, selection,
clipboard, input methods).
