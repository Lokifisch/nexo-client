# Game sandboxing: plan (2026-12-06)

Status: **plan only, nothing built.** Source: Modrinth's article (2026-12-01), its support
article "Sandboxing technical details", and `packages/modrinth-sandbox` in `modrinth/code`.
Pages read through a fetch agent; the crate's `backend/{linux,macos,windows}`, `api/`, `ffi/`,
`agent/` were **not** read. Verify those before step 1.

## What it is

Run the Minecraft JVM inside an OS sandbox so a malicious mod can't read browser/Discord
credentials or write outside the instance.

| OS | Backend |
|---|---|
| Windows | AppContainer |
| macOS | Seatbelt |
| Linux | Bubblewrap (`bwrap` must be installed), or the Flatpak portal when the launcher is itself a Flatpak |

- `$HOME`, XDG dirs, `%APPDATA%`, `%LOCALAPPDATA%` and temp dirs are **redirected to isolated
  folders** that persist between sandboxed runs. Documents is read-only on Windows.
- Readable/writable: system files, what Minecraft needs, user-whitelisted folders, files chosen
  through a file dialog or drag-and-drop. Browser/Discord credential folders stay blocked even if
  whitelisted. Network, USB/input devices and `$PATH` programs are not restricted.
- **No per-mod permissions** (a grant would cover the whole process).
- The game gets a **fake access token**; a local proxy swaps in the real one. A Java agent patches
  authlib, Realms, SDL/NFD/TFD file dialogs and open-URI calls to go through the launcher.
- Detection: env `INSIDE_MODRINTH_SANDBOX`.

## Licence

The crate is `MIT OR Apache-2.0` (Cargo.toml, README, `LICENSE-MIT` "Copyright 2026 Modrinth").
Our `Client/` is MIT, so using it as a dependency is compatible: **take the MIT option**, keep the
copyright notice, add to the launcher's licence screen. The monorepo root licence returned 404,
so confirm no file in the crate dir carries a different licence, and **depend only on that
package, never copy code from elsewhere in `modrinth/code`** (the app is a different story and
`Client-legacy/` GPL rules still apply). Do not read or copy Modrinth App code.

## Does it fit Nexo? Conflicts to settle first

The sandbox redirects `$HOME`/XDG, which is exactly where Nexo keeps shared state. Each needs a
decision before this ships:

1. **`<data>/capes-shared/`, `appearance.txt`, options-sync files, `accounts.dat`/`accounts.kc.dat`**:
   the mod reads these from `~/.local/share/nexo`. Fix: whitelist read-only the specific files, or
   pass the paths in through `extra_environment`. The account store must **not** be exposed to
   the game process at all if sandboxing is on (that is the point); the mod's own sign-in uses its
   own store, so decide whether the shared store is skipped when sandboxed.
2. **Hardware key (`hwkey.rs`, `HwKey` in the mod) and keyring (`secret-tool`)**: reads CPU/board/GPU
   ids and talks to the session keyring; both likely break or change under the sandbox. A different
   key means the mod's store won't decrypt. Treat the sandboxed mod as a separate identity or skip.
3. **Live mod loading (`hotload/`)**: self-attached agent + `redefineClasses`. Probably works inside
   the JVM, but the store's downloads land in `mods/` (inside the instance, fine) and the
   self-attach may need `/proc/self` and a writable temp dir. Test.
4. **Replay buffer / ffmpeg**: `NexoFfmpeg` looks in `<shared data>/ffmpeg/`, the PATH, or
   downloads. Output is `<game dir>/nexo-replays/` (inside the instance, fine). The download
   path writes to shared data: blocked.
5. **LAN tunnel (QUIC/UDP to `relay.nexomc.dev`)**, badge/emote/capes APIs: network is open, fine.
6. **Fake token vs mod's Mojang sign-in proof** (`MojangIdentityProof`, `join`/`hasJoined` for
   badges, emotes, capes): it calls Mojang with the game's access token, which would be the fake
   one. Fix: honour the `minecraft.api.xyz.host` properties (authlib route), or prove identity via
   the launcher.
7. **Discord Rich Presence** needs the Discord IPC socket: blocked by design. Document it.
8. **Paper servers / hosting** (`paper_server/`, `hosting/`): not the game; leave unsandboxed (v1).
9. **Mods with custom folders** (Litematica, WorldEdit, Axiom, schematics): user whitelist UI.

## Plan

**Step 0: spike (about 1 day, throwaway branch).** Add the crate as a path/git dependency (not on
crates.io as far as I know; pin a commit). Launch the vanilla `Nexo` instance through
`SandboxEnv::spawn` on Linux with Bubblewrap. Confirm: window opens, audio, GL, controller, Nexo Mod
loads, `/whois`, capes load, replay saves. Record what fails. **Gate: if the mod can't sign in or
read its shared state, stop and decide on the conflicts above before building UI.** Also decide
how to handle `die_with_parent` and our `RunningGames` watcher (`running.rs`).

**Step 1: core wiring (`nexo-core`).**
- New `sandbox.rs` with the one place that touches the crate: `available() -> Result<(), Reason>`
  (Linux: `bwrap` missing → message to install it), and `wrap(command, instance, rules)`.
- `minecraft/launch.rs::build_command` currently returns a `tokio::process::Command` and
  `launch` calls `.spawn()`. The crate spawns its own `SandboxChild`. Add a second launch path
  returning a boxed "child" enum so `RunningGames::register` can watch both (it needs `wait`,
  `kill`, `id`). Keep the unsandboxed path **byte-for-byte unchanged**.
- Settings: `Settings.sandbox: SandboxMode { Off (default), On }`; instance override
  `Option<bool>`; `sandbox_folders: Vec<PathBuf>` (global) + per instance. Serde defaults so old
  `settings.json` loads.
- Windows `run_default()` helper: the crate relaunches the same binary as a helper at start of
  `main`; add that call to `nexo-app/src/main.rs` before iced starts.

**Step 2: Nexo Mod coupling.** Pass sandbox state to the mod (env `INSIDE_MODRINTH_SANDBOX` is
Modrinth's; ours: set `NEXO_SANDBOXED=1`). In the mod: skip features that can't work (Discord
presence, shared-store read) with a clear one-line message instead of silent failure. Tactical and
Legit both; no new capability, so no edition split. Run `Mod/tools/*` checks for touched areas and
rebuild both jars (standing rule 1).

**Step 3: UI (`nexo-app`).** Settings: one toggle ("Run the game in a sandbox", short blurb saying
what it stops and doesn't); per-instance override in instance settings; "Allowed folders" list with
add/remove (folder picker); a warning row when `bwrap` is missing; a note on first enable listing
what stops working (Discord presence, mods needing folders outside the instance). Use `lively`
widgets and `theme::` colours only. Screens added need a dev screenshot entry
(`NEXO_DEV_SCREEN`). Wording must not claim safety it doesn't give: Modrinth itself says escapes are
possible and a malicious mod can still act as the user on servers.

**Step 4: tests.** `cargo test` stays offline: unit-test settings migration, the sandbox-or-not
decision, and the wrap function's path rules (assert the instance dir is read-write, the data dir
and keyring are not). One `#[ignore]` live test that launches a no-op JVM command through the
sandbox and checks it cannot read a canary file in a fake `$HOME`. Per the project rule a type
check is not a run: verify by launching and screenshotting.

**Step 5: platforms.** Linux first (the dev machine; `bwrap` 0.13.1 is installed). Windows and macOS
are CI-built only (`release.yml`) and **untested by us**; ship them behind the toggle with a
"beta" label, or ship Linux first. No mac build exists at all.

**Step 6: release.** `make install-user` (standing rule 2), code-review pass, release via the tag
workflow. Landing page/changelog mention. Release notes say: off by default, Linux needs `bwrap`.

## Decisions for you

1. Ship Linux-only first, or all three behind a beta label? (I recommend Linux first.)
2. Default off, like Modrinth, or on for new instances? (I recommend off until step 0 is clean.)
3. Account store when sandboxed: hide it entirely (safer) or expose it read-only (mod keeps working)?
4. Is this worth doing now? It adds a dependency on an unreleased, 5-day-old crate whose API is
   `#[non_exhaustive]` and still moving. Pin a commit and budget for churn.

## Risks

- Crate is new; Modrinth hasn't finished its own rollout and says it will change.
- Flatpak/Bubblewrap behaviour differs; drag-and-drop on X11 is limited.
- A false sense of security. Wording and docs must stay honest.
- Extra `libseccomp` and `fuser` (FUSE) native dependencies on Linux; check the `.deb` and AUR
  packaging (`packaging/`) can supply them.

## Spike result (2026-12-06, Linux, crate commit b3d4581, scratch clone, not in Client/)

- Built `modrinth-sandbox --example run` in 1m17s. **Needs JDK 21**: `build.rs` runs the crate's
  Gradle wrapper (agent jar), which fails on JDK 27 ("major version 71"). Every Nexo build, the
  release workflow, `.deb` and AUR packaging would need a JDK + Gradle + network for it.
- Must build inside the full `modrinth/code` workspace (all members' manifests are needed), so a
  git dependency on one package may not resolve cleanly: **vendor the crate or test a git dep first.**
- Under `bwrap`: real `$HOME` and `~/.local/share/nexo` are **not visible**; read-only paths are
  read-only; read-write paths write through to the host; network works (HTTPS to nexomc.dev, 200).
- Paths under `/tmp` cannot be exposed ("Flatpak's private /tmp"); persistent/cache dirs work.
- Runtime pieces started: FUSE file sharing (`/dev/fuse`) and `xdg-dbus-proxy`. Both become runtime
  dependencies on Linux, along with `bwrap`.
- **Not yet tested:** an actual Minecraft launch, the Nexo Mod inside the sandbox, Windows, macOS.

### Launch spike (2026-12-06, later)

- Spike program (scratch, outside `Client/`): depends on `nexo-core` and `modrinth-sandbox` by path,
  builds the real launch command with `Launcher::build_command` (fake account), splits it into the
  crate's `MinecraftCommand` fields and calls `setup_minecraft_command` + `SandboxEnv::spawn`.
  Binary: `~/.cache/nexo-sandbox-spike/target/debug/nexo-sandbox-spike <instance-id> [--dry]`.
  Build needs `+1.95.0`, `JAVA_HOME=java-21`, and `TMPDIR`/`CARGO_TARGET_DIR` off `/tmp`
  (`/tmp` is a 3.9 GB tmpfs; the build filled it).
- `--dry` for `fabric-26-1-2-3` passes: 38 JVM args, 69 read-only paths, 3 read-write paths
  (instance dir, `assets/skins`, the sandbox's own persistent home). Only the instance dir is
  writable in the Nexo data tree, so `capes-shared/`, `appearance.txt` and the account store are
  not visible to the game, as predicted.
- Without `sandbox_api_child` there is no auth proxy or Java agent, so this spike runs with a fake
  token and offline: mod sign-in, badges, emotes and capes cannot be judged from it.
### Real launch result (2026-12-06, Linux, `fabric-26-1-2-3`, Minecraft 26.3, Nexo Mod Tactical)

**It works.** Launched through the sandbox with the fake account, on the owner's Wayland session:
window "Nexo Client 26.3" open, OpenGL 4.6 on the Intel GPU (Mesa), OpenAL started on the headset,
Fabric + all instance mods loaded, Nexo Mod initialised (native core 0.4.0 loaded, HUD, QoL menu,
voice chat hooked, miniplayer on the session D-Bus). Expected failures only: fake token (401, Realms
JWT), Discord IPC socket not reachable. `accounts.dat` / `accounts.kc.dat` were not modified.

**Keyring finding (fixed in the mod, 2026-12-06):** `KeychainKey.resolve()` refuses to mint a key when
`<shared data>/accounts.kc.dat` exists. In the sandbox that directory is hidden, so the guard did not
fire and the mod logged "Created account key in the OS keychain". **Corrected after investigating:** this
did NOT touch the host keyring. Inside the sandbox `secret-tool` has no secret service (the crate's
D-Bus proxy allows only notifications, portals and input methods, nothing for
`org.freedesktop.secrets`), so libsecret falls back to a private file keyring at
`<persistent dir>/data/keyrings/default.keyring`. Proof: the host item is still 44 bytes (the launcher's
value); the sandbox's value was 45 bytes (the mod's key plus a newline) and survived across sandbox runs
in that file. The earlier note that the keyring was "reachable" was wrong; the probe was reading the
sandbox's own keyring. What was really wrong: a sandboxed mod ended up with a key no other program shares.
**Fix:** `KeychainKey.resolve()` now returns `null` (hardware key only) when `NEXO_SANDBOXED` or
Modrinth's `INSIDE_MODRINTH_SANDBOX` is set. Nothing to change in the sandbox for the secret service.

### Malicious-mod probe (2026-12-06, harmless test mod, same launch)

A probe mod (`~/.cache/nexo-sandbox-spike/probe/`, loaded with `-Dfabric.addMods`) tried what a hostile
mod would. Unsandboxed baseline: **everything succeeded** (shell, network, loopback services, `~/.ssh`,
browser/Discord/Signal dirs, shell history, `~/.claude/.env`, Nexo account files, keyring, autostart
write). Sandboxed (report: `~/.cache/nexo-sandbox-spike/probe-report-sandboxed.txt`):

| Attempt | Result in the sandbox |
|---|---|
| Shell (`id`, `echo`, `ls`) | **Runs**, but as an unnamed uid in its own PID namespace (6 processes visible, not 323); `ls` of the real home shows an empty skeleton |
| Read `~/.ssh`, `~/.gnupg`, browser/Discord/Signal dirs, shell history, `~/.claude/.env`, Nexo accounts/settings, a canary file | **Hidden** (absent / NoSuchFile) |
| Write to home, `/tmp`, `/etc`, autostart | Reports "allowed", but **lands in the sandbox's throwaway filesystem**; verified nothing appeared on the host |
| Write in the instance dir | Allowed (by design) |
| Env | No secret-looking variable names (the host shell had one) |
| HTTP/HTTPS to random sites | **Allowed** (by design; includes plain http) |
| TCP to host `127.0.0.1` (ssh 22, Pulse 31337, CUPS 631) | **Open: the host's loopback services are reachable** |
| OS keyring via `secret-tool` | Returned a value, but from the **sandbox's own file keyring**, not the host's (see the keyring finding above; the probe's original "REACHABLE" label was misleading) |
| D-Bus session socket, Wayland, X11 sockets | Visible (the game needs display); the D-Bus socket is a filtered proxy |

Residual holes to close or accept: (1) loopback services on the host (needs network off for the game, or
a filtered network namespace; the crate only has an all-or-nothing `allow_network`); (2) any mod can still
use the network freely, so it can call home with whatever the game can see.
Cleaned up afterwards: canary and probe files removed, host verified untouched.

Still untested: Windows, macOS, the auth proxy + Java agent path (spike used none, so sign-in proof,
badges, emotes and capes are unjudged), drag-and-drop, controllers, live mod loading, replay save.
Build cost reminder: JDK 21 + Gradle for the agent jar; `/tmp` can fill during the build.
