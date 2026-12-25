# Client Testing

- `cargo test` is offline (about 240 tests). `cargo test --test live_apis -- --ignored` hits the real Mojang, Fabric and Modrinth APIs: run it after touching `minecraft::meta`, `minecraft::fabric` or `modrinth` ([[Launch Pipeline]], [[Modrinth Browser]]).
- `hosting_end_to_end` runs hosting for real, including a ping through the tunnel ([[Server Hosting]], [[Relay Tunnel]], [[Server Ping]]).
- Headless screenshots: debug builds take `NEXO_DEV_SCREEN=...`; `widget_frames` renders frames without a window; use scratch data, never the real data dir ([[Animated Widgets]], [[Themes and Fonts]]).
- A type check is not a run: launch and screenshot.
- After any change: `make install-user` to rebuild and reinstall the app.

Mod-side equivalents: [[Testing Tools]]. Hub: [[Client Home]].
