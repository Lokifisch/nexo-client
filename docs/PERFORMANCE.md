# Performance overview (2026-12-06)

One machine (4 cores, 7 GB RAM, Intel GPU, Linux), measured once. Treat differences under ~10% as noise.

## 1. The launchers themselves (rerun, 45 s each, three runs, averages)

Each launcher was started alone and sampled every 0.5 s across its whole process session: CPU from
`/proc` (percent of one core, so 100% is one full core), memory as PSS (shared pages split fairly, the
honest number) with RSS beside it, and the first moment `hyprctl` lists a mapped window of that session.
"Rest" is the 30 to 45 s average, with the launcher sitting on its home screen. NoRisk was the freshly
updated AppImage (changed today, 103 MB).

| Launcher | Window up | Peak CPU, first 20 s | CPU at rest | CPU time, 45 s | Memory PSS (RSS) | Processes |
|---|---|---|---|---|---|---|
| **Nexo** | 0.8 s | 47% | **16%** | 7.3 s | **70 MB** (80) | 1 |
| Prism | 0.5 s | 71% | **0.1%** | 0.4 s | 74 MB (105) | 1 |
| Modrinth App | 1.2 s | 264% | 0.4% | 9.9 s | 465 MB (612) | 4 |
| NoRisk Client | 1.0 s | 281% | **141%** | 55 s | 615 MB (885) | 4 |

Reading it: Nexo and Prism are small and native; Modrinth and NoRisk carry a web view and about six to nine
times the memory. Window times are limited by the 0.5 s sampling. **Nexo's 16% at rest is a real cost**:
the animated background (shader sky and particles) keeps redrawing on the home screen, where Prism and
Modrinth do nothing. NoRisk is far worse at rest (about 1.4 cores while idle), though it may be fetching
news or animating; I did not check what it was doing. Reduce motion in Nexo's Appearance settings should
lower that; not measured here.

## 2. Minecraft startup, normal vs sandboxed (Nexo)

Instance `fabric-26-1-2-3` (Minecraft 26.3, about 45 mods including Sodium, Iris, Nexo Mod). Timer starts when
the launcher spawns the game and stops when `latest.log` first shows `Reloading ResourceManager`, the point where
the game's own engine start-up is done and asset loading begins. Six runs each, alternating, a 6 s pause between.

| Run | 1 | 2 | 3 | 4 | 5 | 6 | Mean |
|---|---|---|---|---|---|---|---|
| Normal (s) | 35.83 | 37.46 | 36.94 | 36.24 | 35.12 | 36.23 | **36.30** |
| Sandboxed (s) | 35.68 | 38.19 | 36.39 | 36.47 | 39.21 | 35.77 | **36.95** |

The sandbox adds about 0.65 s (1.8%) on average, which is inside the run-to-run spread (35.1 to 39.2 s). The
sandboxed runs here used the same launch command with a fake token, network on, and the harness build of the
sandbox, not the new Settings screen. Not measured: frame rate or memory while playing, disk-heavy worlds, and the
cost of the sandbox's file sharing during long sessions. Those are the places a FUSE-based layer could cost more.

## How to repeat

Harness and scripts: `~/.cache/nexo-sandbox-spike/` (`lm.sh` for launchers, the `--plain` and `--time` flags of the
spike binary for startup). Raw numbers: `launchers.txt`, `startup.txt` in the same folder.

## 3. Nexo's idle CPU and Reduce motion (2026-12-06)

Home screen, 30 to 45 s average, percent of one core, two to three runs each (`appearance.txt` restored after).

| Setting | CPU at rest |
|---|---|
| Default (old and new build) | 16% |
| Background set to Off only | 15% |
| Reduce motion only, old build | 4% |
| Reduce motion plus background Off, old build | 0.1% |
| **Reduce motion, new build** | **0.0%** |

Two separate costs: the 3D figure's idle animation (about 11%, already gated by Reduce motion) and the animated
background (about 4%, which only its own Off stopped). The new build ties the background to Reduce motion as well,
and the setting's help text now says so. Default settings still idle at 16%.
