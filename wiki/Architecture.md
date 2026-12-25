# Architecture

A two-crate Rust workspace.

- `crates/nexo-core`: all logic, **no UI dependency**. Instances, auth, Java, Mojang download, Fabric, launch command, Modrinth, mrpack, hosting, Paper servers, settings, skins, capes, self-update, whois.
- `crates/nexo-app`: the thin iced frontend. `update` is a pure state transition; every real operation is an async `Task` into nexo-core, so the window keeps painting during a ~1,000-file install.

Rust is pinned in `rust-toolchain.toml`. About 38k lines and 240+ tests. iced gotcha: annotate the `.theme()` closure parameter (`|_state: &App|`) or the compiler blames the whole `iced::application` chain.

UI conventions: [[Animated Widgets]], [[Themes and Fonts]]. Logic areas: [[Instances]], [[Launch Pipeline]], [[Server Hosting]]. Tests: [[Client Testing]]. Hub: [[Client Home]].
