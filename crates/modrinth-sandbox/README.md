# modrinth-sandbox (vendored)

Copy of `packages/modrinth-sandbox` from <https://github.com/modrinth/code>, commit `b3d458164d081a069ea86ab615e6383de1baf743`
(2026-12-04), dual-licensed **MIT OR Apache-2.0** (`LICENSE-MIT`, `LICENSE-APACHE`; "Copyright 2026 Modrinth").
Nexo uses it under the MIT terms. Nothing else from `modrinth/code` is used or copied.

Changes made here:

- `Cargo.toml`: workspace inheritance replaced by explicit versions; `cdylib`/`staticlib` and the C header dropped.
- `src/ffi/` removed (C bindings), and `pub mod ffi;` removed from `lib.rs`.
- `build.rs` writes an empty `SandboxAgent.jar` instead of running Gradle. The Java agent (token proxy, file-dialog
  forwarding) is therefore **not available**; callers must leave `MinecraftCommand::sandbox_api_child` as `None`.
- `agent/`, `examples/`, `justfile`, `cbindgen.toml` not copied.

- `SandboxCommand.extra_bwrap_args` (Linux/Bubblewrap): extra flags placed before `--`. Nexo's "Approve" network mode uses it for `--uid 0 --gid 0 --cap-add CAP_NET_ADMIN --cap-add CAP_SETPCAP`, so a small wrapper inside the sandbox can set up a redirect and then drop every capability before the game starts.

Re-vendoring: copy `src/` again, repeat the changes above, and update the commit hash.
